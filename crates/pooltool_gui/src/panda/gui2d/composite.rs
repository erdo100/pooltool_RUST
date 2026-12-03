//! No Python original (Panda3D blends the 2D layer onto the frame buffer in the
//! numbers of the colors; Bevy blends in linear light)
//!
//! Panda3D draws on a frame buffer that has no gamma: the color of a translucent
//! card is `a * color + (1 - a) * what is there`, as plain numbers. Bevy renders
//! into an sRGB texture and blends in linear light, so a translucent white frame
//! over a dark backdrop comes out far lighter than in pooltool. The fix is to draw
//! the whole 2D layer where the numbers are blended as they are, and to put it on
//! the scene in the same way:
//!
//! 1. the *layer camera* draws everything under `render2d` into an `Rgba16Float`
//!    image (a high-dynamic-range camera blends the numbers as they are) that is
//!    cleared to transparent black; the colors of the draw entities are the
//!    numbers of pooltool's colors, unconverted, and the textures are `Rgba8Unorm`;
//!    the result is the layer premultiplied by its coverage `a`;
//! 2. the *composite camera* ([`Gui2dCamera`](super::Gui2dCamera), which draws
//!    nothing itself) runs one fullscreen pass after the 3D cameras:
//!    `encode(scene) * (1 - a) + layer`, back to the sRGB texture
//!    (`composite.wgsl`).
//!
//! Drawing "over" is associative, so the layer on its own and then on the scene is
//! what Panda computes draw by draw.

use bevy::core_pipeline::fullscreen_material::fullscreen_material_system;
use bevy::core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d};

use crate::simplepbr::tonemap::SimplePbrTonemap;
use bevy::ecs::error::BevyError;
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::texture_2d;
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId,
    Canonical, ColorTargetState, ColorWrites, FragmentState, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor,
    ShaderStages, Specializer, SpecializerKey, TextureFormat, TextureSampleType, Variants,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;

/// Marks the composite camera and names the image of the layer it puts on the scene.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct Gui2dComposite {
    pub layer: Handle<Image>,
}

#[derive(Resource, Clone)]
struct CompositeShader(Handle<Shader>);

/// Adds the render-world half of the composite. The main-world half (cameras and the
/// size of the layer image) is in `gui2d.rs`.
pub struct CompositePlugin;

impl Plugin for CompositePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() else {
            return;
        };
        let shader = shaders.add(Shader::from_wgsl(
            include_str!("composite.wgsl"),
            "pooltool_gui/gui2d_composite.wgsl",
        ));
        app.add_plugins(ExtractComponentPlugin::<Gui2dComposite>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(CompositeShader(shader))
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                composite_system
                    .in_set(Core3dSystems::PostProcess)
                    // on the camera of the scene, after the tonemapping of simplepbr
                    .after(fullscreen_material_system::<SimplePbrTonemap>),
            );
    }
}

#[derive(Resource)]
struct CompositePipeline {
    layout: BindGroupLayoutDescriptor,
    variants: Variants<RenderPipeline, CompositeSpecializer>,
}

struct CompositeSpecializer;

#[derive(PartialEq, Eq, Hash, Clone, Copy, SpecializerKey)]
struct CompositeKey {
    target_format: TextureFormat,
}

impl Specializer<RenderPipeline> for CompositeSpecializer {
    type Key = CompositeKey;

    fn specialize(
        &self,
        key: Self::Key,
        descriptor: &mut RenderPipelineDescriptor,
    ) -> Result<Canonical<Self::Key>, BevyError> {
        descriptor.fragment_mut()?.set_target(
            0,
            ColorTargetState {
                format: key.target_format,
                blend: None,
                write_mask: ColorWrites::ALL,
            },
        );
        Ok(key)
    }
}

fn init_pipeline(
    mut commands: Commands,
    shader: Res<CompositeShader>,
    fullscreen_shader: Res<FullscreenShader>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "gui2d_composite_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
    );
    let descriptor = RenderPipelineDescriptor {
        label: Some("gui2d_composite_pipeline".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen_shader.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: shader.0.clone(),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba8UnormSrgb,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    };
    commands.insert_resource(CompositePipeline {
        layout,
        variants: Variants::new(CompositeSpecializer, descriptor),
    });
}

#[derive(Component)]
struct CompositePipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    pipeline: Option<ResMut<CompositePipeline>>,
    views: Query<(Entity, &ExtractedView, Option<&Gui2dComposite>)>,
) -> Result<(), BevyError> {
    let Some(mut pipeline) = pipeline else {
        return Ok(());
    };
    for (entity, view, composite) in &views {
        if composite.is_none() {
            commands.entity(entity).remove::<CompositePipelineId>();
            continue;
        }
        let id = pipeline.variants.specialize(
            &pipeline_cache,
            CompositeKey {
                target_format: view.target_format,
            },
        )?;
        commands.entity(entity).insert(CompositePipelineId(id));
    }
    Ok(())
}

fn composite_system(
    view: ViewQuery<(&ViewTarget, &Gui2dComposite, &CompositePipelineId)>,
    pipeline_cache: Res<PipelineCache>,
    pipeline: Option<Res<CompositePipeline>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (view_target, composite, pipeline_id) = view.into_inner();
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(render_pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else {
        return;
    };
    let Some(layer) = images.get(&composite.layer) else {
        return;
    };
    let post_process = view_target.post_process_write();
    let bind_group = ctx.render_device().create_bind_group(
        "gui2d_composite_bind_group",
        &pipeline_cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((post_process.source, &layer.texture_view)),
    );
    let descriptor = RenderPassDescriptor {
        label: Some("gui2d_composite_pass"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post_process.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&descriptor);
    pass.set_pipeline(render_pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..3, 0..1);
}
