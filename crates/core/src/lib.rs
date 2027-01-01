//! Reading, counting and pricing. Knows nothing about windows or the tray, so
//! everything here can be tested with made-up records.

#![forbid(unsafe_code)]

mod antigravity;
mod claude;
mod codex;
mod database;
mod hash;
mod index;
mod period;
mod prices;
mod protobuf;
mod record;
mod sync;
#[cfg(test)]
mod test_folder;
pub mod text;
mod tool;

pub use index::{Index, IndexError, Total, default_index_path};
pub use period::start_of_day;
pub use prices::{Price, Prices};
pub use record::{Response, Tokens};
pub use sync::{Problems, sync};
pub use tool::Tool;
