//! TMIO register offsets and status bits; no board addresses.
pub const CMD: usize = 0x00;
pub const PORT: usize = 0x02;
pub const ARG: usize = 0x04;
pub const STOP: usize = 0x08;
pub const STOP_ON_COUNT: u16 = 1 << 8;
pub const COUNT: usize = 0x0a;
pub const RESPONSE: usize = 0x0c;
pub const STATUS: usize = 0x1c;
pub const MASK: usize = 0x20;
pub const CLOCK: usize = 0x24;
pub const LENGTH: usize = 0x26;
pub const OPTION: usize = 0x28;
pub const FIFO: usize = 0x30;
pub const DATA_CTL: usize = 0xd8;
pub const RESET: usize = 0xe0;
pub const DATA32_CTL: usize = 0x100;
pub const COMMAND_DONE: u32 = 1;
pub const DATA_DONE: u32 = 4;
pub const REMOVE: u32 = 1 << 3;
pub const PRESENT: u32 = 1 << 5;
pub const RECEIVE: u32 = 1 << 24;
pub const TRANSMIT: u32 = 1 << 25;
pub const BUSY: u32 = 1 << 30;
pub const TIMEOUT: u32 = (1 << 19) | (1 << 22);
pub const CRC: u32 = 1 << 17;
pub const ERRORS: u32 = 0x807f_0000;
pub const COMPLETIONS: u32 = COMMAND_DONE | DATA_DONE | REMOVE | RECEIVE | TRANSMIT | ERRORS;

// Command fields are hardware encodings, independent of any board or OS.
tock_registers::register_bitfields![u16,
    pub CommandRegister [
        Index OFFSET(0) NUMBITS(6) [],
        AppPrefix OFFSET(6) NUMBITS(1) [],
        Response OFFSET(8) NUMBITS(3) [NoResponse = 3, Short = 4, Busy = 5, Long = 6, NoCrc = 7],
        Data OFFSET(11) NUMBITS(1) [],
        Read OFFSET(12) NUMBITS(1) [],
        Multi OFFSET(13) NUMBITS(1) []
    ]
];
