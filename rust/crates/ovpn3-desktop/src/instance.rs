//! Khóa tiến trình và kích hoạt qua Unix socket, xác minh UID ở hai đầu.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};
#[derive(Debug, thiserror::Error)]
pub enum InstanceError {
    #[error("Runtime dir không an toàn")]
    UnsafeRuntimeDir,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
pub enum AcquireOutcome {
    Primary(Instance),
    Activated,
    LegacyRunning,
}
pub struct Instance {
    _lock: File,
    pub listener: UnixListener,
    pub legacy: Option<UnixListener>,
}
fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}
fn check_socket(path: &Path) -> Result<bool, InstanceError> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_socket() && m.uid() == uid() => Ok(true),
        Ok(_) => Err(InstanceError::UnsafeRuntimeDir),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn connect(path: &Path) -> Result<UnixStream, InstanceError> {
    let s = UnixStream::connect(path)?;
    if rustix::net::sockopt::socket_peercred(&s)
        .map_err(std::io::Error::from)?
        .uid
        .as_raw()
        != uid()
    {
        return Err(InstanceError::UnsafeRuntimeDir);
    }
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    s.set_write_timeout(Some(Duration::from_secs(1)))?;
    Ok(s)
}
impl Instance {
    /// Nhận giao thức Qt cũ, chỉ kích hoạt khi peer cùng UID và gửi đúng `show`.
    pub fn accept_legacy_activation(listener: &UnixListener) -> Result<(), InstanceError> {
        let (mut stream, _) = listener.accept()?;
        if rustix::net::sockopt::socket_peercred(&stream)
            .map_err(std::io::Error::from)?
            .uid
            .as_raw()
            != uid()
        {
            return Err(InstanceError::UnsafeRuntimeDir);
        }
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut message = [0; 4];
        stream.read_exact(&mut message)?;
        if &message != b"show" {
            return Err(InstanceError::UnsafeRuntimeDir);
        }
        Ok(())
    }
    pub fn acquire(
        root: Option<&Path>,
        token: Option<&str>,
        legacy_override: Option<&Path>,
    ) -> Result<AcquireOutcome, InstanceError> {
        let runtime = if let Some(r) = root {
            r.join("runtime")
        } else if let Some(r) = std::env::var_os("XDG_RUNTIME_DIR") {
            PathBuf::from(r).join("openvpn3-gui")
        } else {
            let p = PathBuf::from(format!("/run/user/{}", uid()));
            verify_dir(&p)?;
            p.join("openvpn3-gui")
        };
        if let Some(parent) = runtime.parent() {
            if !parent.exists() && root.is_some() {
                fs::create_dir_all(parent)?;
            }
        }
        match fs::create_dir(&runtime) {
            Ok(()) => fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700))?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
        verify_dir(&runtime)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(runtime.join("controller.lock"))?;
        let socket = runtime.join("instance.sock");
        if let Err(e) = lock.try_lock() {
            return match e {
                std::fs::TryLockError::WouldBlock => {
                    if !check_socket(&socket)? {
                        return Err(InstanceError::UnsafeRuntimeDir);
                    }
                    let mut s = connect(&socket)?;
                    let token = token.unwrap_or("");
                    if token.contains(['\n', '\r']) {
                        return Err(InstanceError::UnsafeRuntimeDir);
                    }
                    s.write_all(format!("ACTIVATE {token}\n").as_bytes())?;
                    let mut ack = [0; 4];
                    s.read_exact(&mut ack)?;
                    if &ack != b"ACK\n" {
                        return Err(InstanceError::UnsafeRuntimeDir);
                    }
                    Ok(AcquireOutcome::Activated)
                }
                std::fs::TryLockError::Error(e) => Err(e.into()),
            };
        }
        let mut legacy_path = legacy_override.map(Path::to_path_buf).or_else(|| {
            root.is_none()
                .then(|| PathBuf::from(format!("/tmp/openvpn3-gui-{}", uid())))
        });
        let skip_legacy = if let Some(p) = &legacy_path {
            match check_socket(p) {
                Ok(_) => false,
                Err(InstanceError::UnsafeRuntimeDir) => {
                    eprintln!("ovpn3-gui: bỏ qua legacy socket không an toàn");
                    true
                }
                Err(e) => return Err(e),
            }
        } else {
            false
        };
        if skip_legacy {
            legacy_path = None;
        }
        if let Some(p) = &legacy_path {
            if check_socket(p)? {
                match connect(p) {
                    Ok(mut s) => {
                        s.write_all(b"show")?;
                        return Ok(AcquireOutcome::LegacyRunning);
                    }
                    Err(InstanceError::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                        ) =>
                    {
                        fs::remove_file(p)?;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if check_socket(&socket)? {
            fs::remove_file(&socket)?;
        }
        let listener = UnixListener::bind(socket)?;
        let legacy = legacy_path.map(UnixListener::bind).transpose()?;
        Ok(AcquireOutcome::Primary(Self {
            _lock: lock,
            listener,
            legacy,
        }))
    }
    pub fn accept_activation(&self) -> Result<Option<String>, InstanceError> {
        let (mut s, _) = self.listener.accept()?;
        if rustix::net::sockopt::socket_peercred(&s)
            .map_err(std::io::Error::from)?
            .uid
            .as_raw()
            != uid()
        {
            return Err(InstanceError::UnsafeRuntimeDir);
        }
        s.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut bytes = vec![];
        for _ in 0..4096 {
            let mut b = [0];
            s.read_exact(&mut b)?;
            if b[0] == b'\n' {
                break;
            }
            bytes.push(b[0]);
        }
        let line = String::from_utf8(bytes).map_err(|_| InstanceError::UnsafeRuntimeDir)?;
        let token = if line == "ACTIVATE" {
            None
        } else {
            Some(
                line.strip_prefix("ACTIVATE ")
                    .ok_or(InstanceError::UnsafeRuntimeDir)?
                    .to_owned(),
            )
        };
        s.write_all(b"ACK\n")?;
        Ok(token.filter(|s| !s.is_empty()))
    }
}
fn verify_dir(p: &Path) -> Result<(), InstanceError> {
    let m = fs::symlink_metadata(p)?;
    if !m.is_dir() || m.uid() != uid() || m.mode() & 0o777 != 0o700 {
        return Err(InstanceError::UnsafeRuntimeDir);
    }
    Ok(())
}
