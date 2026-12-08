// CHIPS-3D WebGPU WGSL Shader Suite
// - Normal-mapped 3D PBR world geometry & hydraulic walls/blocks
// - Animated 3D shallow-water liquid surface (Fresnel, shoreline foam, caustics)
// - Scrolling neon force-floor conveyors & glowing magma beds
// - HD-2D standing/billboarded 128x128 sprites & projected floor decals
// - Volumetric flames, fire-lit billowing smoke, sparks, water droplets & height/distance fog

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    cam_pos: vec4<f32>,          // xyz = camera world pos, w = time (sec)
    cam_right: vec4<f32>,        // xyz = camera right, w = camera_mode (0=Diorama, 1=2D, 2=Chase3D, 3=FP3D)
    cam_up: vec4<f32>,           // xyz = camera up, w = fog_density
    sun_dir: vec4<f32>,          // xyz = directional light dir (to light), w = ambient_intensity
    fog_color: vec4<f32>,        // rgb = fog color, w = active point light count
    lights_pos_rad: array<vec4<f32>, 24>, // xyz = light pos, w = radius
    lights_col_int: array<vec4<f32>, 24>, // rgb = light color, w = intensity
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var albedo_tex: texture_2d_array<f32>;
@group(0) @binding(2) var material_tex: texture_2d_array<f32>;
@group(0) @binding(3) var tex_sampler: sampler;

struct WorldVertexInput {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) layer: u32,
    @location(5) flags: u32,
};

struct WorldVaryings {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) flags: u32,
};

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 3; i = i + 1) {
        v += a * noise2(q);
        q = q * 2.03 + vec2<f32>(17.1, 31.7);
        a *= 0.5;
    }
    return v;
}

fn tonemap_srgb(hdr: vec3<f32>) -> vec3<f32> {
    let x = max(hdr, vec3<f32>(0.0));
    let mapped = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    return pow(mapped, vec3<f32>(1.0 / 2.2));
}

fn apply_volumetric_fog(rgb: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let fog_density = scene.cam_up.w;
    if (fog_density <= 0.0001) {
        return rgb;
    }
    let time = scene.cam_pos.w;
    let dist = distance(scene.cam_pos.xyz, world_pos);

    // Distance exponential fog
    let dist_fog = 1.0 - exp(-fog_density * max(dist - 4.5, 0.0));

    // Low-lying creeping ground mist tendrils hugging recessed basins and corridors
    let mist_noise = fbm2(world_pos.xz * 0.55 + vec2<f32>(time * 0.14, -time * 0.09));
    let height_fade = clamp(1.0 - (world_pos.y + 0.25) / 0.85, 0.0, 1.0);
    let ground_mist = height_fade * height_fade * mist_noise * clamp(fog_density * 11.0, 0.0, 0.42);

    let total_fog = clamp(dist_fog + ground_mist, 0.0, 0.92);
    let mist_tint = mix(scene.fog_color.rgb, scene.fog_color.rgb * vec3<f32>(1.15, 1.20, 1.28), ground_mist);
    return mix(rgb, mist_tint, total_fog);
}

fn evaluate_lighting(
    albedo: vec3<f32>,
    world_pos: vec3<f32>,
    n_world: vec3<f32>,
    roughness: f32,
    emissive: f32,
    ao: f32,
) -> vec3<f32> {
    let view_dir = normalize(scene.cam_pos.xyz - world_pos);
    let sun_l = normalize(scene.sun_dir.xyz);
    let sun_ndl = max(dot(n_world, sun_l), 0.0);
    let hemi = 0.5 + 0.5 * n_world.y;
    let ambient = albedo * mix(vec3<f32>(0.15, 0.17, 0.24), vec3<f32>(0.36, 0.40, 0.48), hemi) * scene.sun_dir.w * ao;

    let half_sun = normalize(sun_l + view_dir);
    let shininess = mix(96.0, 8.0, roughness);
    let spec_strength = mix(0.65, 0.06, roughness);
    let sun_spec = pow(max(dot(n_world, half_sun), 0.0), shininess) * spec_strength * sun_ndl;

    var lit = ambient + albedo * vec3<f32>(1.0, 0.97, 0.92) * (sun_ndl * 0.78) + vec3<f32>(sun_spec);

    // Dynamic point lights (Fire tiles, Fireballs, Exits, Teleporters, IC Chips, Explosions, Visor)
    let count = i32(scene.fog_color.w);
    for (var i = 0; i < count; i = i + 1) {
        let lp = scene.lights_pos_rad[i];
        let lc = scene.lights_col_int[i];
        let to_light = lp.xyz - world_pos;
        let dist = length(to_light);
        if (dist < lp.w && dist > 0.001) {
            let ldir = to_light / dist;
            let atten = pow(clamp(1.0 - dist / lp.w, 0.0, 1.0), 1.8) * lc.w;
            // Wrap diffuse slightly so standing 2.5D sprites glow warmly from adjacent fires
            let ndl = clamp(dot(n_world, ldir) * 0.75 + 0.25, 0.0, 1.0);
            let h = normalize(ldir + view_dir);
            let p_spec = pow(max(dot(n_world, h), 0.0), shininess) * spec_strength * 0.7;
            lit += (albedo * ndl + vec3<f32>(p_spec)) * lc.rgb * atten;
        }
    }

    lit += albedo * (emissive * 1.35);
    return lit;
}

fn perturb_normal(geom_n: vec3<f32>, map_xy: vec2<f32>) -> vec3<f32> {
    let t_n = vec3<f32>(map_xy * 2.0 - 1.0, 1.0);
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(geom_n.y) > 0.92);
    let tangent = normalize(cross(up, geom_n));
    let bitangent = cross(geom_n, tangent);
    return normalize(tangent * t_n.x + bitangent * t_n.y + geom_n * t_n.z);
}

@vertex
fn vs_world(in: WorldVertexInput) -> WorldVaryings {
    var out: WorldVaryings;
    out.clip_pos = scene.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.normal = in.normal;
    out.uv = in.uv;
    out.color = in.color;
    out.layer = in.layer;
    out.flags = in.flags;
    return out;
}

@fragment
fn fs_world(in: WorldVaryings) -> @location(0) vec4<f32> {
    let time = scene.cam_pos.w;
    var uv = in.uv;

    // Flag 3..6 = Force floor conveyor UV scrolling (N, S, E, W)
    if (in.flags == 3u) {
        uv = fract(uv + vec2<f32>(0.0, time * 1.35));
    } else if (in.flags == 4u) {
        uv = fract(uv + vec2<f32>(0.0, -time * 1.35));
    } else if (in.flags == 5u) {
        uv = fract(uv + vec2<f32>(-time * 1.35, 0.0));
    } else if (in.flags == 6u) {
        uv = fract(uv + vec2<f32>(time * 1.35, 0.0));
    }

    let tex_col = textureSampleLevel(albedo_tex, tex_sampler, uv, i32(in.layer), 0.0);
    let mat_col = textureSampleLevel(material_tex, tex_sampler, uv, i32(in.layer), 0.0);

    // Flag 1: Animated 3D Shallow-Water Liquid Surface
    if (in.flags == 1u) {
        let uv1 = fract(in.world_pos.xz * 0.75 + vec2<f32>(time * 0.09, time * 0.06));
        let uv2 = fract(in.world_pos.xz * 1.15 - vec2<f32>(time * 0.07, -time * 0.11));
        let c1 = textureSampleLevel(albedo_tex, tex_sampler, uv1, i32(in.layer), 0.0).rgb;
        let c2 = textureSampleLevel(albedo_tex, tex_sampler, uv2, i32(in.layer), 0.0).rgb;
        let m1 = textureSampleLevel(material_tex, tex_sampler, uv1, i32(in.layer), 0.0);
        let m2 = textureSampleLevel(material_tex, tex_sampler, uv2, i32(in.layer), 0.0);

        let n_world = perturb_normal(normalize(in.normal), mix(m1.xy, m2.xy, 0.5));
        let view_dir = normalize(scene.cam_pos.xyz - in.world_pos);
        let fresnel = pow(1.0 - max(dot(n_world, view_dir), 0.0), 3.2);

        var water_rgb = mix(c1, c2, 0.5) * in.color.rgb;
        // Crest & shoreline white foam passed in in.color.a
        let foam = clamp(in.color.a, 0.0, 1.0);
        water_rgb = mix(water_rgb, vec3<f32>(0.88, 0.97, 1.0), foam * 0.75);

        var lit = evaluate_lighting(water_rgb, in.world_pos, n_world, 0.06, 0.18 + foam * 0.25, 1.0);
        let sky_refl = vec3<f32>(0.42, 0.72, 0.98);
        lit = mix(lit, sky_refl, fresnel * 0.45);
        lit = apply_volumetric_fog(lit, in.world_pos);
        return vec4<f32>(tonemap_srgb(lit), 0.86);
    }

    // Flag 2: Pulsing Molten Magma / Fire Bed
    if (in.flags == 2u) {
        let pulse = 0.78 + 0.22 * sin(time * 6.5 + in.world_pos.x * 3.1 + in.world_pos.z * 2.7);
        let uv_m = fract(uv + vec2<f32>(sin(time * 0.6) * 0.04, cos(time * 0.5) * 0.04));
        let magma_c = textureSampleLevel(albedo_tex, tex_sampler, uv_m, i32(in.layer), 0.0).rgb * pulse;
        let magma_m = textureSampleLevel(material_tex, tex_sampler, uv_m, i32(in.layer), 0.0);
        let n_world = perturb_normal(normalize(in.normal), magma_m.xy);
        var lit = evaluate_lighting(magma_c, in.world_pos, n_world, magma_m.z, magma_m.w * pulse, 1.0);
        lit = apply_volumetric_fog(lit, in.world_pos);
        return vec4<f32>(tonemap_srgb(lit), 1.0);
    }

    // Flag 7: Untextured 3D Rigid-Body Debris Shard
    if (in.flags == 7u) {
        let n_world = normalize(in.normal);
        var lit = evaluate_lighting(in.color.rgb, in.world_pos, n_world, 0.55, 0.08, 1.0);
        lit = apply_volumetric_fog(lit, in.world_pos);
        return vec4<f32>(tonemap_srgb(lit), in.color.a);
    }

    let albedo = tex_col.rgb * in.color.rgb;
    let n_world = perturb_normal(normalize(in.normal), mat_col.xy);
    var lit = evaluate_lighting(albedo, in.world_pos, n_world, mat_col.z, mat_col.w, in.color.a);
    lit = apply_volumetric_fog(lit, in.world_pos);
    return vec4<f32>(tonemap_srgb(lit), 1.0);
}

@fragment
fn fs_sprite_cutout(in: WorldVaryings) -> @location(0) vec4<f32> {
    // Flag 8: Soft Procedural Contact Shadow Disc under sprites
    if (in.flags == 8u) {
        let d = length(in.uv * 2.0 - 1.0);
        if (d > 0.82) {
            discard;
        }
        return vec4<f32>(0.02, 0.03, 0.05, 1.0);
    }

    let tex_col = textureSampleLevel(albedo_tex, tex_sampler, in.uv, i32(in.layer), 0.0);
    if (tex_col.a < 0.42) {
        discard;
    }
    let mat_col = textureSampleLevel(material_tex, tex_sampler, in.uv, i32(in.layer), 0.0);
    let n_world = perturb_normal(normalize(in.normal), mat_col.xy);
    var lit = evaluate_lighting(
        tex_col.rgb * in.color.rgb,
        in.world_pos,
        n_world,
        mat_col.z,
        mat_col.w,
        1.0,
    );
    lit = apply_volumetric_fog(lit, in.world_pos);
    return vec4<f32>(tonemap_srgb(lit), 1.0);
}

@fragment
fn fs_alpha_decal(in: WorldVaryings) -> @location(0) vec4<f32> {
    // Soft ground contact shadow disc (blended!)
    if (in.flags == 8u) {
        let d = length(in.uv * 2.0 - 1.0);
        let alpha = pow(clamp(1.0 - d, 0.0, 1.0), 1.8) * in.color.a;
        if (alpha < 0.01) {
            discard;
        }
        return vec4<f32>(0.02, 0.03, 0.06, alpha);
    }

    // Translucent 3D Panel Energy Barrier (flag 9)
    if (in.flags == 9u) {
        let time = scene.cam_pos.w;
        let scan = 0.65 + 0.35 * sin(in.uv.y * 28.0 - time * 8.0);
        let edge = 1.0 - smoothstep(0.0, 0.16, min(min(in.uv.x, 1.0 - in.uv.x), min(in.uv.y, 1.0 - in.uv.y)));
        let alpha = clamp(0.28 * scan + edge * 0.55, 0.0, 0.88);
        let col = mix(vec3<f32>(0.16, 0.78, 1.0), vec3<f32>(0.75, 0.98, 1.0), edge);
        return vec4<f32>(apply_volumetric_fog(col, in.world_pos), alpha);
    }

    let tex_col = textureSampleLevel(albedo_tex, tex_sampler, in.uv, i32(in.layer), 0.0);
    let alpha = tex_col.a * in.color.a;
    if (alpha < 0.015) {
        discard;
    }
    let mat_col = textureSampleLevel(material_tex, tex_sampler, in.uv, i32(in.layer), 0.0);
    var lit = evaluate_lighting(
        tex_col.rgb * in.color.rgb,
        in.world_pos,
        normalize(in.normal),
        mat_col.z,
        mat_col.w,
        1.0,
    );
    lit = apply_volumetric_fog(lit, in.world_pos);
    return vec4<f32>(tonemap_srgb(lit), alpha);
}

// ============================================================================
// GPU-Instanced Volumetric Particles (Flames, Fire-Lit Smoke, Sparks, Splash)
// ============================================================================

struct ParticleInstance {
    @location(0) center: vec3<f32>,
    @location(1) size: f32,
    @location(2) color: vec4<f32>,
    @location(3) life_ratio: f32,
    @location(4) kind: u32,
    @location(5) seed: f32,
};

struct ParticleVaryings {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) life_ratio: f32,
    @location(4) @interpolate(flat) kind: u32,
    @location(5) seed: f32,
};

@vertex
fn vs_particle(
    @builtin(vertex_index) vid: u32,
    inst: ParticleInstance,
) -> ParticleVaryings {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let q = quad[vid];
    // Flames stretch slightly taller vertically for realistic fire tongues
    let y_scale = select(1.0, 1.45, inst.kind == 0u);
    let world = inst.center
        + scene.cam_right.xyz * (q.x * inst.size)
        + scene.cam_up.xyz * (q.y * inst.size * y_scale);

    var out: ParticleVaryings;
    out.clip_pos = scene.view_proj * vec4<f32>(world, 1.0);
    out.world_pos = world;
    out.uv = q * 0.5 + 0.5;
    out.color = inst.color;
    out.life_ratio = inst.life_ratio;
    out.kind = inst.kind;
    out.seed = inst.seed;
    return out;
}

@fragment
fn fs_particle_smoke(in: ParticleVaryings) -> @location(0) vec4<f32> {
    let time = scene.cam_pos.w;
    let p = in.uv * 2.0 - 1.0;
    let r = length(p);
    let n = fbm2(in.uv * 3.8 + vec2<f32>(in.seed, -time * 1.4));
    let shape = clamp(1.0 - r + (n - 0.5) * 0.45, 0.0, 1.0);
    let fade_in = smoothstep(0.0, 0.15, in.life_ratio);
    let fade_out = 1.0 - smoothstep(0.45, 1.0, in.life_ratio);
    let alpha = shape * shape * fade_in * fade_out * in.color.a;
    if (alpha < 0.01) {
        discard;
    }

    // Fake 3D puff normal so nearby Fires & Explosions light the underside of smoke plumes orange!
    let puff_n = normalize(vec3<f32>(p.x * 0.6, p.y * 0.6 + 0.35, sqrt(max(1.0 - dot(p, p), 0.05))));
    var rgb = evaluate_lighting(in.color.rgb, in.world_pos, puff_n, 0.92, 0.0, 1.0);
    rgb = apply_volumetric_fog(rgb, in.world_pos);
    return vec4<f32>(tonemap_srgb(rgb), alpha);
}

@fragment
fn fs_particle_glow(in: ParticleVaryings) -> @location(0) vec4<f32> {
    let time = scene.cam_pos.w;
    let p = in.uv * 2.0 - 1.0;

    if (in.kind == 0u) {
        // Volumetric Turbulent Flame Tongue (Blackbody core -> orange -> crimson)
        let taper = mix(1.0, 0.38, in.uv.y);
        let warp = (noise2(vec2<f32>(in.uv.x * 3.2 + in.seed, in.uv.y * 4.5 - time * 9.0)) - 0.5) * 0.45;
        let d = length(vec2<f32>((p.x + warp) / max(taper, 0.15), p.y));
        let heat = clamp(1.12 - d, 0.0, 1.0) * (1.0 - in.life_ratio * 0.85);
        if (heat < 0.03) {
            discard;
        }
        let col_low = vec3<f32>(0.92, 0.16, 0.02);
        let col_mid = vec3<f32>(1.0, 0.58, 0.08);
        let col_hot = vec3<f32>(1.0, 0.97, 0.72);
        var flame = mix(col_low, col_mid, clamp(heat * 1.6, 0.0, 1.0));
        flame = mix(flame, col_hot, pow(clamp(heat, 0.0, 1.0), 2.4));
        let a = clamp(heat * 1.25, 0.0, 1.0) * in.color.a;
        return vec4<f32>(flame * a, a * 0.35); // Premultiplied additive-alpha hybrid!
    }

    if (in.kind == 3u) {
        // Specular Water Droplet / Splash Foam
        let r = length(p);
        if (r > 1.0) {
            discard;
        }
        let body = smoothstep(1.0, 0.35, r);
        let glint = pow(clamp(1.0 - length(p - vec2<f32>(-0.28, 0.30)), 0.0, 1.0), 4.0);
        let fade = 1.0 - in.life_ratio * in.life_ratio;
        let a = body * fade * in.color.a;
        let rgb = in.color.rgb + vec3<f32>(glint * 0.85);
        return vec4<f32>(rgb * a, a * 0.65);
    }

    // Sparks & Quantum Portal Motes
    let r = length(p);
    let glow = pow(clamp(1.0 - r, 0.0, 1.0), 2.2) * (1.0 - in.life_ratio);
    if (glow < 0.015) {
        discard;
    }
    let hot = mix(in.color.rgb, vec3<f32>(1.0, 1.0, 1.0), pow(clamp(1.0 - r, 0.0, 1.0), 3.0) * 0.65);
    return vec4<f32>(hot * glow, glow * 0.25);
}

// ============================================================================
// Classic 2D Pixel-Exact Orthographic Pipeline (Win95 1:1 & Amiga Smooth)
// ============================================================================

fn linear_to_srgb_exact(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(lo, hi, x > vec3<f32>(0.0031308));
}

@fragment
fn fs_retro_2d(in: WorldVaryings) -> @location(0) vec4<f32> {
    // Sample unconditionally at top of fragment shader to satisfy strict WebGPU uniformity
    let tex_col = textureSampleLevel(albedo_tex, tex_sampler, in.uv, i32(in.layer), 0.0);

    // Clip cleanly to the 9x9 tile viewport rectangle passed in scene.sun_dir.xyz = (vp_x, vp_y, 9.0)
    let vp = scene.sun_dir;
    if (in.world_pos.x < vp.x || in.world_pos.x > vp.x + vp.z ||
        in.world_pos.z < vp.y || in.world_pos.z > vp.y + vp.z) {
        discard;
    }

    // Flag 10: Untextured solid color quad (Amiga copper-blind wipe slats)
    if (in.flags == 10u) {
        return in.color;
    }

    if (tex_col.a < 0.5) {
        discard;
    }

    let raw_rgb = tex_col.rgb * in.color.rgb;
    let out_rgb = select(raw_rgb, linear_to_srgb_exact(raw_rgb), vp.w > 0.5);
    return vec4<f32>(out_rgb, 1.0);
}
