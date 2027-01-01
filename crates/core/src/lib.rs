//! Reading, counting and pricing. Knows nothing about windows or the tray, so
//! everything here can be tested with made-up records.

#![forbid(unsafe_code)]

mod tool;

pub use tool::Tool;
