use crate::model::Phase;
macro_rules! wire_enum {
 ($name:ident { $($variant:ident = $value:literal),* $(,)? }) => {
 #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
 pub enum $name { $($variant,)* Unknown(u32) }
 impl From<u32> for $name { fn from(value:u32)->Self {match value {$($value=>Self::$variant,)* n=>Self::Unknown(n)}}}
 impl $name {pub fn code(self)->u32 {match self {$(Self::$variant=>$value,)* Self::Unknown(n)=>n}}}
 };
}
wire_enum!(StatusMajor {Unset=0,CfgError=1,Connection=2,Session=3,Pkcs11=4,Process=5});
wire_enum!(StatusMinor {Unset=0,CfgError=1,CfgOk=2,CfgInlineMissing=3,CfgRequireUser=4,ConnInit=5,ConnConnecting=6,ConnConnected=7,ConnDisconnecting=8,ConnDisconnected=9,ConnFailed=10,ConnAuthFailed=11,ConnReconnecting=12,ConnPausing=13,ConnPaused=14,ConnResuming=15,ConnDone=16,SessNew=17,SessBackendCompleted=18,SessRemoved=19,SessAuthUserpass=20,SessAuthChallenge=21,SessAuthUrl=22,Pkcs11Sign=23,Pkcs11Encrypt=24,Pkcs11Decrypt=25,Pkcs11Verify=26,ProcStarted=27,ProcStopped=28,ProcKilled=29});
wire_enum!(ClientAttentionType {Unset=0,Credentials=1,Pkcs11=2,AccessPerm=3});
wire_enum!(ClientAttentionGroup {Unset=0,UserPassword=1,HttpProxyCreds=2,PkPassphrase=3,ChallengeStatic=4,ChallengeDynamic=5,ChallengeAuthPending=6,Pkcs11Sign=7,Pkcs11Decrypt=8,OpenUrl=9});
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotPurpose {
    VpnCredentials,
    ProxyCredentials,
    PrivateKeyPassphrase,
    ChallengeStatic,
    ChallengeDynamic,
    AuthPending,
    Pkcs11,
    WebAuth,
    Unsupported,
}
impl ClientAttentionGroup {
    pub fn purpose(self) -> SlotPurpose {
        match self {
            Self::UserPassword => SlotPurpose::VpnCredentials,
            Self::HttpProxyCreds => SlotPurpose::ProxyCredentials,
            Self::PkPassphrase => SlotPurpose::PrivateKeyPassphrase,
            Self::ChallengeStatic => SlotPurpose::ChallengeStatic,
            Self::ChallengeDynamic => SlotPurpose::ChallengeDynamic,
            Self::ChallengeAuthPending => SlotPurpose::AuthPending,
            Self::Pkcs11Sign | Self::Pkcs11Decrypt => SlotPurpose::Pkcs11,
            Self::OpenUrl => SlotPurpose::WebAuth,
            Self::Unset | Self::Unknown(_) => SlotPurpose::Unsupported,
        }
    }
}
pub fn to_phase(major: StatusMajor, minor: StatusMinor) -> Option<Phase> {
    if matches!(major, StatusMajor::Unknown(_)) {
        return None;
    }
    use StatusMinor::*;
    Some(match minor {
        Unset | Unknown(_) => return None,
        CfgError | CfgInlineMissing | ConnFailed => Phase::Failed,
        CfgOk => Phase::Ready,
        CfgRequireUser | SessAuthUserpass | SessAuthChallenge | SessAuthUrl | Pkcs11Sign
        | Pkcs11Encrypt | Pkcs11Decrypt | Pkcs11Verify => Phase::Waiting,
        ConnInit | ConnConnecting | SessNew | ProcStarted => Phase::Connecting,
        ConnConnected => Phase::Connected,
        ConnDisconnecting => Phase::Disconnecting,
        ConnDisconnected | ConnDone | SessBackendCompleted | SessRemoved | ProcStopped
        | ProcKilled => Phase::Done,
        ConnAuthFailed => Phase::AuthFailed,
        ConnReconnecting => Phase::Reconnecting,
        ConnPausing | ConnPaused => Phase::Paused,
        ConnResuming => Phase::Resuming,
    })
}
