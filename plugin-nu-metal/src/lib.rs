//! Dedicated "GGD Nu Metal" plugin identity over the KONTRA shell.
use kontra_plugin::{KontraParams, SinglePlugin};
use moose::prelude::*;

pub struct NuMetalProfile;

impl kontra_plugin::SingleProfile for NuMetalProfile {
    const CONFIG: &'static str = "nu-metal.json";
}

moose::plugin! {
    plugin: SinglePlugin<NuMetalProfile>,
    params: KontraParams,
    tasks: [kontra_plugin::Tick]
}
