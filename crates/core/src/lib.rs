//! Reading, counting and pricing. Knows nothing about windows or the tray, so
//! everything here can be tested with made-up records.

#![forbid(unsafe_code)]

mod prices;
mod record;
mod tool;

pub use prices::{Price, Prices};
pub use record::Tokens;
pub use tool::Tool;
