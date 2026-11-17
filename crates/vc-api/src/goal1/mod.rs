//! What is left of the Goal 1 types. The IgH backend still exchanges
//! eight digital outputs and eight digital inputs as two `u8`s; Goal 2
//! step 2.5 moves it to the process image and this module is removed.

/// Number of digital output channels (EL2008) and input channels (EL1008).
pub const CHANNELS: usize = 8;
