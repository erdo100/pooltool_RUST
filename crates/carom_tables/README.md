# carom_tables

Procedural 3D models of three-cushion (carom) tables for pooltool_RUST. pooltool draws its
billiard tables (`BILLIARD_WIP`, `SUMTOTHREE_WIP`) as a bare playing surface (the `null`
model); this crate builds four styled tables and writes them as glTF binary files next to
pooltool's own table models. A port of the procedural table of the sibling project
pooltool_unreal (`PtCaromTableBuilder.cpp`, `PtTableMesh.cpp`, `PtCaromStyle.cpp`).

```
cargo run -p carom_tables --release --bin build-carom-tables     # writes assets/models/table/carom_*/
cargo test -p carom_tables
cargo run -p carom_tables --release --example preview -- <file.glb> <out.png> --view corner
```

## Styles and cloths

| style id (model name) | display name | default cloth |
|---|---|---|
| `tournament` (`carom_tournament`), the default | Tournament | blue |
| `black_ash_fluted` | Black ash, fluted legs | grey |
| `anthracite_curved` | Anthracite curved apron | blue |
| `black_frame_v_legs` | Black frame, V legs | blue |

Cloths: `blue` (the default), `green`, `grey`. One file per style: the cloth is its own material
(`cloth`) with a neutral baked texture, so the cloth is chosen by setting that material's
`baseColorFactor` (no extra files). The factors of all three cloths are in the `extras` of the
`cloth` material (`carom_cloth_factors`) and in `carom_tables::style::CLOTHS` /
`glb::cloth_base_color_factor`.

## The files

`assets/models/table/carom_<id>/carom_<id>.glb`: the layout pooltool's `TableModelDescr.get_path`
looks for (`table/{name}/{name}.glb`, with the plain file used when there is no `_pbr` variant).
Frame: pooltool's, as for `seven_foot_showood.glb` (glTF y-up, which the loader turns into z-up):
playing surface `x` in `0..w`, `y` in `0..l`, cloth at `z = 0`, metres.

* one node per part: `cloth` (bed and cushions), `rail`, `rail_edge`, `apron`, `trim`, `insert`,
  `diamond`, `corner`, `underside`, `leg`, `leg_trim`, `foot`, `skirt`, `panel`, `panel_display`
  (only the parts a style has), each with a material of the same name;
* the node `lamp` (children `lamp_body`, `lamp_light`): hide it for views above `lights_height`
  (1.99 m); a lamp hanger reaches 1.6 m above the lamp;
* scene `extras`: `carom_style`, `carom_display_name`, `carom_lamp_node`, and `carom_table_box`
  (`x_min`, `x_max`, `y_min`, `y_max`, `top`, `floor` in pooltool's axes, everything but the lamp:
  what `TableRender.bounding_box` measures when the lamp node is left out);
* materials are glTF metallic-roughness; wood and cloth have base color textures (1024 x 1024 JPEG,
  repeat, mip-map filter), clear coats use `KHR_materials_clearcoat`, lamp glow uses `emissiveFactor`
  and `KHR_materials_emissive_strength` (both are declared in `extensionsUsed`, none is required).
