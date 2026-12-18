//! Dedicated "GGD Modern & Massive" plugin identity over the KONTRA shell.
use kontra_plugin::{KontraParams, SinglePlugin};
use moose::prelude::*;

pub struct ModernMassiveProfile;

impl kontra_plugin::SingleProfile for ModernMassiveProfile {
    const CONFIG: &'static str = "modern-massive.json";
}

moose::plugin! {
    plugin: SinglePlugin<ModernMassiveProfile>,
    params: KontraParams,
    tasks: [kontra_plugin::Tick]
}
