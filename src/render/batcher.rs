//! Cross-frame buffered procedural PBR scene batcher for the 3D diorama courtyard.

use unbound_3d_core::{Aabb, CameraState, LightingConfig, MeshData, PbrVertex, Submesh};
use unbound_3d_host::Viewport3DHostController;
use unbound_engine::render::geometry::{
    append_cylinder, append_ground_quad, append_octahedron, append_oriented_box, append_pyramid,
    append_ring,
};
use unbound_engine::render::{FollowCameraConfig, FollowCameraRig};

use crate::contracts::{RenderSceneSnapshot, StaticBlockSnapshot};
use crate::render::materials::{
    MaterialPalette, MaterialSlot, diorama_lighting_config, linear_to_srgb,
};

/// Reused per-material vertex/index scratch buckets to avoid per-frame allocations.
#[derive(Debug, Clone)]
pub struct BatchScratchBuffers {
    vertices: [Vec<PbrVertex>; MaterialSlot::COUNT],
    indices: [Vec<u32>; MaterialSlot::COUNT],
}

impl Default for BatchScratchBuffers {
    fn default() -> Self {
        Self::new()
    }
}

impl BatchScratchBuffers {
    /// Create empty scratch buffers for all material slots.
    #[must_use]
    pub fn new() -> Self {
        Self {
            vertices: std::array::from_fn(|_| Vec::new()),
            indices: std::array::from_fn(|_| Vec::new()),
        }
    }

    /// Clear contents while retaining heap capacity.
    pub fn clear(&mut self) {
        for v in &mut self.vertices {
            v.clear();
        }
        for i in &mut self.indices {
            i.clear();
        }
    }

    fn bucket(&mut self, slot: MaterialSlot) -> (&mut Vec<PbrVertex>, &mut Vec<u32>) {
        let idx = slot.index();
        (&mut self.vertices[idx], &mut self.indices[idx])
    }
}

/// Summary metrics for one batched frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchStats {
    /// Total merged vertex count.
    pub vertex_count: usize,
    /// Total merged index count.
    pub index_count: usize,
    /// Number of emitted submeshes.
    pub submesh_count: usize,
}

/// Procedural PBR scene batcher synchronized to [`Viewport3DHostController`].
#[derive(Debug)]
pub struct DioramaSceneBatcher {
    camera_rig: FollowCameraRig,
    lighting: LightingConfig,
    scratch: BatchScratchBuffers,
    last_stats: BatchStats,
}

impl Default for DioramaSceneBatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl DioramaSceneBatcher {
    /// Create a batcher with diorama courtyard lighting and smooth follow camera.
    #[must_use]
    pub fn new() -> Self {
        let cam_cfg = FollowCameraConfig {
            smoothing_speed: 12.0,
            ..FollowCameraConfig::default()
        };
        Self {
            camera_rig: FollowCameraRig::with_config(cam_cfg),
            lighting: diorama_lighting_config(),
            scratch: BatchScratchBuffers::new(),
            last_stats: BatchStats::default(),
        }
    }

    /// Access the camera rig mutably (for snap-to on reset/start).
    pub fn camera_rig_mut(&mut self) -> &mut FollowCameraRig {
        &mut self.camera_rig
    }

    /// Update follow camera interpolation for this frame.
    pub fn prepare_frame(&mut self, scene: &RenderSceneSnapshot, dt: f32) {
        self.camera_rig.update(scene.camera_target, dt);
    }

    /// Return the current 3D camera state.
    #[must_use]
    pub fn camera_state(&self) -> CameraState {
        self.camera_rig.camera_state()
    }

    /// Build batched courtyard geometry and push camera, lighting, and mesh to the host.
    pub fn sync_to_host_buffered(
        &mut self,
        host: &Viewport3DHostController,
        scene: &RenderSceneSnapshot,
    ) -> BatchStats {
        let mut mesh = MeshData::new(
            Vec::new(),
            Vec::new(),
            Vec::new(),
            MaterialPalette::build_materials(),
        );
        let stats = self.build_mesh_into(scene, &mut mesh);
        host.set_camera(Some(self.camera_state()));
        host.set_lighting(self.lighting);
        host.set_mesh(mesh);
        stats
    }

    /// Populate `out` with merged submeshes for the given scene snapshot.
    pub fn build_mesh_into(
        &mut self,
        scene: &RenderSceneSnapshot,
        out: &mut MeshData,
    ) -> BatchStats {
        self.scratch.clear();
        self.populate_buckets(scene);

        out.vertices.clear();
        out.indices.clear();
        out.submeshes.clear();
        if out.materials.len() != MaterialSlot::COUNT {
            out.materials = MaterialPalette::build_materials();
        }

        for slot in MaterialSlot::ALL {
            let idx = slot.index();
            let b_verts = &self.scratch.vertices[idx];
            let b_idx = &self.scratch.indices[idx];
            if b_idx.is_empty() {
                continue;
            }
            let vertex_base = out.vertices.len() as u32;
            let index_offset = out.indices.len() as u32;
            out.vertices.extend_from_slice(b_verts);
            out.indices.extend(b_idx.iter().map(|i| i + vertex_base));
            out.submeshes
                .push(Submesh::new(index_offset, b_idx.len() as u32, idx));
        }

        out.bounds = Aabb::from_vertices(&out.vertices);
        let stats = BatchStats {
            vertex_count: out.vertices.len(),
            index_count: out.indices.len(),
            submesh_count: out.submeshes.len(),
        };
        self.last_stats = stats;
        stats
    }

    fn populate_buckets(&mut self, scene: &RenderSceneSnapshot) {
        self.emit_courtyard_floor();
        self.emit_courtyard_architecture(scene);
        self.emit_moving_platform(scene);
        self.emit_pressure_plate(scene);
        self.emit_stone_gate(scene);
        self.emit_push_crate(scene);
        self.emit_sanctuary_goal(scene);
        if !scene.relic_collected {
            self.emit_bonus_relic(scene);
        }
        self.emit_hero(scene);
        self.emit_patrol_guard(scene);
    }

    fn emit_courtyard_floor(&mut self) {
        let (v, i) = self.scratch.bucket(MaterialSlot::CourtyardFloor);
        let tile_size = 2.0_f32;
        let half_tile = tile_size * 0.5;
        let dark_slate = linear_to_srgb([0.14, 0.17, 0.22]);
        let light_slate = linear_to_srgb([0.19, 0.23, 0.29]);
        let sanct_dark = linear_to_srgb([0.16, 0.22, 0.24]);
        let sanct_light = linear_to_srgb([0.22, 0.29, 0.31]);

        for gx in -6_i32..6 {
            for gz in -6_i32..6 {
                let cx = (gx as f32 + 0.5) * tile_size;
                let cz = (gz as f32 + 0.5) * tile_size;
                let checker = (gx + gz).rem_euclid(2) == 0;
                let color = if cz < -4.5 {
                    if checker { sanct_light } else { sanct_dark }
                } else if checker {
                    light_slate
                } else {
                    dark_slate
                };
                append_ground_quad(v, i, [cx, 0.0, cz], half_tile, half_tile, color);
            }
        }
    }

    fn emit_courtyard_architecture(&mut self, scene: &RenderSceneSnapshot) {
        let stone = linear_to_srgb([0.46, 0.44, 0.40]);
        let warm_stone = linear_to_srgb([0.55, 0.51, 0.44]);
        let dark_stone = linear_to_srgb([0.33, 0.34, 0.36]);

        let (v, i) = self.scratch.bucket(MaterialSlot::StoneArchitecture);

        // Perimeter walls.
        append_oriented_box(v, i, [0.0, 1.4, 10.5], [12.4, 1.4, 0.4], 0.0, dark_stone);
        append_oriented_box(v, i, [0.0, 1.8, -12.0], [12.4, 1.8, 0.4], 0.0, dark_stone);
        append_oriented_box(v, i, [-12.0, 1.6, -0.75], [0.4, 1.6, 11.6], 0.0, dark_stone);
        append_oriented_box(v, i, [12.0, 1.6, -0.75], [0.4, 1.6, 11.6], 0.0, dark_stone);

        // Partition walls flanking the central stone gate.
        append_oriented_box(v, i, [-7.0, 1.8, -4.5], [5.0, 1.8, 0.45], 0.0, stone);
        append_oriented_box(v, i, [7.0, 1.8, -4.5], [5.0, 1.8, 0.45], 0.0, stone);
        // Gate lintel archway above the opening.
        append_oriented_box(v, i, [0.0, 3.65, -4.5], [2.45, 0.38, 0.55], 0.0, warm_stone);
        append_oriented_box(v, i, [-2.2, 1.9, -4.5], [0.35, 1.9, 0.58], 0.0, warm_stone);
        append_oriented_box(v, i, [2.2, 1.9, -4.5], [0.35, 1.9, 0.58], 0.0, warm_stone);

        // Central courtyard pillar with plinth and capital.
        emit_static_block(v, i, scene.pillar_block, stone);
        append_oriented_box(
            v,
            i,
            [
                scene.pillar_block.center.x,
                0.18,
                scene.pillar_block.center.z,
            ],
            [1.05, 0.18, 1.05],
            0.0,
            warm_stone,
        );
        append_oriented_box(
            v,
            i,
            [
                scene.pillar_block.center.x,
                3.05,
                scene.pillar_block.center.z,
            ],
            [1.05, 0.16, 1.05],
            0.0,
            warm_stone,
        );

        // 6-step eastern staircase & upper terrace.
        for (idx, step) in scene.stair_steps.iter().enumerate() {
            let tint = if idx % 2 == 0 { warm_stone } else { stone };
            emit_static_block(v, i, *step, tint);
        }
        emit_static_block(v, i, scene.terrace_block, warm_stone);
    }

    fn emit_moving_platform(&mut self, scene: &RenderSceneSnapshot) {
        let p = scene.moving_platform_pos;
        let h = scene.moving_platform_half_extents;
        let deck_color = linear_to_srgb([0.24, 0.38, 0.52]);
        let trim_color = linear_to_srgb([0.42, 0.78, 0.94]);

        let (v, i) = self.scratch.bucket(MaterialSlot::MetallicAccent);
        append_oriented_box(v, i, [p.x, p.y, p.z], [h.x, h.y, h.z], 0.0, deck_color);
        // Perimeter rail trim on top edge.
        append_oriented_box(
            v,
            i,
            [p.x, p.y + h.y + 0.04, p.z - h.z + 0.08],
            [h.x, 0.04, 0.08],
            0.0,
            trim_color,
        );
        append_oriented_box(
            v,
            i,
            [p.x, p.y + h.y + 0.04, p.z + h.z - 0.08],
            [h.x, 0.04, 0.08],
            0.0,
            trim_color,
        );
    }

    fn emit_pressure_plate(&mut self, scene: &RenderSceneSnapshot) {
        let p = scene.plate_pos;
        let base_color = linear_to_srgb([0.30, 0.32, 0.36]);
        {
            let (v, i) = self.scratch.bucket(MaterialSlot::StoneArchitecture);
            append_cylinder(
                v,
                i,
                [p.x, 0.0, p.z],
                scene.plate_radius + 0.14,
                0.08,
                16,
                base_color,
            );
        }

        let slot = if scene.plate_activated {
            MaterialSlot::ActiveGlow
        } else {
            MaterialSlot::LockedGlow
        };
        let glow_color = if scene.plate_activated {
            linear_to_srgb([0.25, 0.96, 0.62])
        } else {
            linear_to_srgb([0.96, 0.42, 0.22])
        };
        let plate_height = if scene.plate_activated { 0.09 } else { 0.14 };
        let (v, i) = self.scratch.bucket(slot);
        append_cylinder(
            v,
            i,
            [p.x, 0.02, p.z],
            scene.plate_radius * 0.85,
            plate_height,
            16,
            glow_color,
        );
        append_ring(
            v,
            i,
            [p.x, 0.11, p.z],
            scene.plate_radius * 0.92,
            scene.plate_radius + 0.08,
            20,
            glow_color,
        );
    }

    fn emit_stone_gate(&mut self, scene: &RenderSceneSnapshot) {
        let g = scene.gate_pos;
        let h = scene.gate_half_extents;
        let gate_stone = linear_to_srgb([0.38, 0.40, 0.46]);
        {
            let (v, i) = self.scratch.bucket(MaterialSlot::StoneArchitecture);
            append_oriented_box(v, i, [g.x, g.y, g.z], [h.x, h.y, h.z], 0.0, gate_stone);
        }

        // Emissive rune bar across gate face indicating locked vs open.
        let slot = if scene.gate_open_ratio >= 0.85 {
            MaterialSlot::ActiveGlow
        } else {
            MaterialSlot::LockedGlow
        };
        let rune_color = if scene.gate_open_ratio >= 0.85 {
            linear_to_srgb([0.22, 0.96, 0.62])
        } else {
            linear_to_srgb([1.0, 0.28, 0.18])
        };
        let (v, i) = self.scratch.bucket(slot);
        append_oriented_box(
            v,
            i,
            [g.x, g.y, g.z + h.z + 0.03],
            [h.x * 0.72, 0.16, 0.04],
            0.0,
            rune_color,
        );
        append_oriented_box(
            v,
            i,
            [g.x, g.y, g.z - h.z - 0.03],
            [h.x * 0.72, 0.16, 0.04],
            0.0,
            rune_color,
        );
    }

    fn emit_push_crate(&mut self, scene: &RenderSceneSnapshot) {
        let c = scene.crate_pos;
        let wood_main = linear_to_srgb([0.72, 0.48, 0.22]);
        let wood_trim = linear_to_srgb([0.46, 0.29, 0.14]);
        {
            let (v, i) = self.scratch.bucket(MaterialSlot::WoodenCrate);
            append_oriented_box(v, i, [c.x, c.y, c.z], [0.44, 0.44, 0.44], 0.0, wood_main);
            // Cross ribs for visual weight readability.
            append_oriented_box(v, i, [c.x, c.y, c.z], [0.47, 0.10, 0.47], 0.0, wood_trim);
            append_oriented_box(v, i, [c.x, c.y, c.z], [0.10, 0.47, 0.47], 0.0, wood_trim);
        }
    }

    fn emit_sanctuary_goal(&mut self, scene: &RenderSceneSnapshot) {
        let g = scene.goal_pos;
        let pulse = (scene.sim_time_secs * 2.2).sin() * 0.12;
        let ped_color = linear_to_srgb([0.48, 0.46, 0.42]);
        {
            let (v, i) = self.scratch.bucket(MaterialSlot::StoneArchitecture);
            append_cylinder(
                v,
                i,
                [g.x, 0.0, g.z],
                scene.goal_radius,
                0.18,
                20,
                ped_color,
            );
        }

        let ring_slot = if scene.gate_open_ratio >= 0.85 {
            MaterialSlot::ActiveGlow
        } else {
            MaterialSlot::RelicGoldGlow
        };
        let ring_color = linear_to_srgb([0.30, 0.96, 0.72]);
        {
            let (v, i) = self.scratch.bucket(ring_slot);
            append_ring(
                v,
                i,
                [g.x, 0.21, g.z],
                scene.goal_radius * 0.65,
                scene.goal_radius * 0.92,
                24,
                ring_color,
            );
        }

        let crystal_color = linear_to_srgb([1.0, 0.84, 0.28]);
        let (v, i) = self.scratch.bucket(MaterialSlot::RelicGoldGlow);
        append_octahedron(
            v,
            i,
            [g.x, 1.45 + pulse, g.z],
            0.52,
            1.65,
            scene.sim_time_secs * 1.4,
            crystal_color,
        );
    }

    fn emit_bonus_relic(&mut self, scene: &RenderSceneSnapshot) {
        let r = scene.relic_pos;
        let bob = (scene.sim_time_secs * 3.0).sin() * 0.14;
        let gold = linear_to_srgb([1.0, 0.82, 0.26]);
        let (v, i) = self.scratch.bucket(MaterialSlot::RelicGoldGlow);
        append_octahedron(
            v,
            i,
            [r.x, r.y + bob, r.z],
            0.34,
            1.5,
            scene.sim_time_secs * 2.2,
            gold,
        );
        append_ring(v, i, [r.x, 1.54, r.z], 0.35, 0.56, 16, gold);
    }

    fn emit_hero(&mut self, scene: &RenderSceneSnapshot) {
        let p = scene.hero_pos;
        let yaw = scene.hero_yaw;
        let cloak = linear_to_srgb([0.16, 0.62, 0.92]);
        let tunic = linear_to_srgb([0.86, 0.90, 0.96]);
        let boots = linear_to_srgb([0.22, 0.20, 0.24]);
        let helm = linear_to_srgb([0.92, 0.78, 0.44]);

        {
            let (v, i) = self.scratch.bucket(MaterialSlot::OpaqueCharacter);
            // Legs / boots base (`hero_pos` is capsule center, bottom ~ p.y - 0.85).
            append_oriented_box(v, i, [p.x, p.y - 0.62, p.z], [0.24, 0.22, 0.22], yaw, boots);
            // Torso tunic.
            append_oriented_box(v, i, [p.x, p.y - 0.08, p.z], [0.30, 0.36, 0.24], yaw, cloak);
            // Head & visor.
            append_oriented_box(v, i, [p.x, p.y + 0.48, p.z], [0.22, 0.22, 0.22], yaw, tunic);
            append_pyramid(v, i, [p.x, p.y + 0.68, p.z], 0.24, 0.24, yaw, helm);
        }

        // Hand-held glowing lantern at BoneSocket-equivalent offset.
        let lp = scene.lantern_pos;
        let lantern_col = linear_to_srgb([1.0, 0.82, 0.35]);
        let (v, i) = self.scratch.bucket(MaterialSlot::RelicGoldGlow);
        append_octahedron(v, i, [lp.x, lp.y, lp.z], 0.14, 1.35, yaw, lantern_col);
    }

    fn emit_patrol_guard(&mut self, scene: &RenderSceneSnapshot) {
        let g = scene.guard_pos;
        let yaw = scene.guard_yaw;
        let armor = linear_to_srgb([0.34, 0.48, 0.62]);
        let core = linear_to_srgb([0.98, 0.52, 0.24]);
        {
            let (v, i) = self.scratch.bucket(MaterialSlot::MetallicAccent);
            append_cylinder(v, i, [g.x, g.y, g.z], 0.36, 1.15, 10, armor);
            append_oriented_box(v, i, [g.x, g.y + 1.05, g.z], [0.46, 0.20, 0.28], yaw, armor);
        }
        let (v, i) = self.scratch.bucket(MaterialSlot::LockedGlow);
        append_octahedron(
            v,
            i,
            [g.x, g.y + 1.50, g.z],
            0.22,
            1.35,
            scene.sim_time_secs * 2.5,
            core,
        );
    }
}

fn emit_static_block(
    vertices: &mut Vec<PbrVertex>,
    indices: &mut Vec<u32>,
    block: StaticBlockSnapshot,
    color: [f32; 3],
) {
    append_oriented_box(
        vertices,
        indices,
        [block.center.x, block.center.y, block.center.z],
        [
            block.half_extents.x,
            block.half_extents.y,
            block.half_extents.z,
        ],
        0.0,
        color,
    );
}
