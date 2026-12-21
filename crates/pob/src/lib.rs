//! Path of Building code/XML decoding, entity extraction and headless calc runner.
//!
//! Ported from the `pobb-gear` Go CLI. A PoB share code is URL-safe base64 over zlib-compressed
//! XML. [`decode`] turns a code into a [`xml::PobDocument`], [`gear::extract`] reads the equipped
//! items and socketed gems from it, and [`item::parse_item`] parses one item's tooltip text.

pub mod analysis;
pub mod build_file;
pub mod compare;
pub mod decode;
pub mod gear;
pub mod item;
pub mod xml;

pub use analysis::{BuildReport, ItemReport, Recommendation, Resistances, Severity, analyze};
pub use build_file::{BuildFile, BuildFileError};
pub use decode::{DecodeError, decode, encode, from_xml};
pub use gear::{BuildSummary, EquippedItem, Gem, PobResistances, SkillGroup, extract, summarize};
pub use item::{ParsedItem, Rarity, parse_item};
