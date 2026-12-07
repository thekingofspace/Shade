use crate::shade_enum;

shade_enum! {
    pub enum ChannelDirection: CHANNEL_DIRECTION {
        Both = 0,
        ClientToServer = 1,
        ServerToClient = 2,
    }
}

shade_enum! {
    pub enum ChannelReliability: CHANNEL_RELIABILITY {
        Reliable = 0,
        Unreliable = 1,
    }
}

shade_enum! {
    pub enum ConnectionState: CONNECTION_STATE {
        Connecting = 0,
        Connected = 1,
        Disconnected = 2,
    }
}

shade_enum! {
    pub enum CloseReason: CLOSE_REASON {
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
}

shade_enum! {
    pub enum ChannelCloseReason: CHANNEL_CLOSE_REASON {
        Closed = 0,
        Removed = 1,
        Left = 2,
        ConnectionClosed = 3,
        NotFound = 4,
        Mismatch = 5,
        Limit = 6,
    }
}

pub static CONNECTION_ENUMS: [&super::EnumDescriptor; 5] =
    [&CHANNEL_DIRECTION, &CHANNEL_RELIABILITY, &CONNECTION_STATE, &CLOSE_REASON, &CHANNEL_CLOSE_REASON];
