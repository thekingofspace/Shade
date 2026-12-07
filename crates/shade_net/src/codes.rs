#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CloseCode {
    Closed = 0,
    Kicked = 1,
    Rejected = 2,
    ServerShutdown = 3,
    ProtocolError = 4,
    VersionMismatch = 5,
    Timeout = 6,
    Flooded = 7,
    ServerFull = 8,
    NotHosting = 9,
    Congested = 10,
    Lost = 11,
}

impl CloseCode {
    pub const ALL: [CloseCode; 12] = [
        Self::Closed,
        Self::Kicked,
        Self::Rejected,
        Self::ServerShutdown,
        Self::ProtocolError,
        Self::VersionMismatch,
        Self::Timeout,
        Self::Flooded,
        Self::ServerFull,
        Self::NotHosting,
        Self::Congested,
        Self::Lost,
    ];

    pub fn from_u32(code: u32) -> Self {
        Self::ALL.get(code as usize).copied().unwrap_or(Self::Closed)
    }

    pub fn code(self) -> u32 {
        self as u32
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Closed => "Closed",
            Self::Kicked => "Kicked",
            Self::Rejected => "Rejected",
            Self::ServerShutdown => "ServerShutdown",
            Self::ProtocolError => "ProtocolError",
            Self::VersionMismatch => "VersionMismatch",
            Self::Timeout => "Timeout",
            Self::Flooded => "Flooded",
            Self::ServerFull => "ServerFull",
            Self::NotHosting => "NotHosting",
            Self::Congested => "Congested",
            Self::Lost => "Lost",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelCode {
    Closed = 0,
    Removed = 1,
    Left = 2,
    ConnectionClosed = 3,
    NotFound = 4,
    Mismatch = 5,
    Limit = 6,
}

impl ChannelCode {
    pub const ALL: [ChannelCode; 7] =
        [Self::Closed, Self::Removed, Self::Left, Self::ConnectionClosed, Self::NotFound, Self::Mismatch, Self::Limit];

    pub fn from_u32(code: u32) -> Self {
        Self::ALL.get(code as usize).copied().unwrap_or(Self::Closed)
    }

    pub fn code(self) -> u32 {
        self as u32
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Closed => "Closed",
            Self::Removed => "Removed",
            Self::Left => "Left",
            Self::ConnectionClosed => "ConnectionClosed",
            Self::NotFound => "NotFound",
            Self::Mismatch => "Mismatch",
            Self::Limit => "Limit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ChannelDirection {
    #[default]
    Both = 0,
    ClientToServer = 1,
    ServerToClient = 2,
}

impl ChannelDirection {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Both),
            1 => Some(Self::ClientToServer),
            2 => Some(Self::ServerToClient),
            _ => None,
        }
    }

    pub fn client_sends(self) -> bool {
        matches!(self, Self::Both | Self::ClientToServer)
    }

    pub fn server_sends(self) -> bool {
        matches!(self, Self::Both | Self::ServerToClient)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::ClientToServer => "ClientToServer",
            Self::ServerToClient => "ServerToClient",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Reliability {
    #[default]
    Reliable = 0,
    Unreliable = 1,
}

impl Reliability {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Reliable),
            1 => Some(Self::Unreliable),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Reliable => "Reliable",
            Self::Unreliable => "Unreliable",
        }
    }
}

pub const ANY: u8 = 0xff;
