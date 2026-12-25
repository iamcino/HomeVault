//! The town in which every login is a house, painted in the materials of
//! Cino UI. Each material builds in its own way: porcelain and ink have the
//! curved eaves of a village hall, glass has cut facets, paper is folded, and
//! wool is a round cottage with snow on it, and lacquer has a tiled roof with
//! lanterns under its eaves.
//!
//! Nothing here knows what is in the vault. How a house looks comes from a
//! random number and from what its owner can see anyway.

mod house;
mod land;
mod logo;
mod material;
mod noel;
mod pen;
pub mod plan;
mod section;
mod tet;

pub use house::{House, Size, ROOM};
pub use land::{disc, hill, tree, HILLS, HILL_MARGIN, TREES};
pub use logo::{keyhole, logo};
pub use material::{hash, Kind, Picture, MARGIN};
pub use noel::{snow, Decor};
pub use section::{door, section, strongbox, DOOR, SECTION, SECTION_ROOF, STRONGBOX};
pub use tet::petals;
