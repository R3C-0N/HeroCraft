// =========================================================================
// HeroCraft - Créateur du Néant (espace plat sur mesure, texels nets)
// =========================================================================

struct VoidUniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // xyz = position de la caméra, w = temps (secondes)
    camera_pos: vec4<f32>,
    // rgb = teinte ambiante du Néant, w = intensité du flash (brèche / plongée)
    ambient_params: vec4<f32>,
    // x = effet de plongée eau (0..1), y = ouverture brèche (0..1), z = chambre du miroir (0..1)
    fx_params: vec4<f32>,
    // 8 lumières ponctuelles locales : xyz = position, w = portée
    light_pos: array<vec4<f32>, 8>,
    // rgb = couleur linéaire * intensité, w = 1 si active
    light_color: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var<uniform> u: VoidUniforms;
@group(1) @binding(0) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(1) var diffuse_sampler: sampler;

struct SkyOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_void_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    let x = f32(i32(vid & 1u) * 4 - 1);
    let y = f32(i32(vid >> 1u) * 4 - 1);
    var out: SkyOut;
    out.clip_pos = vec4<f32>(x, y, 1.0, 1.0);
    out.ndc = vec2<f32>(x, y);
    return out;
}

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn sample_mirror_sanctuary(dir: vec3<f32>, t: f32) -> vec3<f32> {
    let depth_grad = smoothstep(-0.35, 0.58, dir.y);
    var water_col = mix(vec3<f32>(0.012, 0.052, 0.135), vec3<f32>(0.045, 0.21, 0.38), depth_grad);
    let warp = value_noise(vec2<f32>(dir.x * 3.2 + t * 0.22, dir.z * 3.2 - t * 0.18));
    let c1 = value_noise(vec2<f32>(dir.x * 5.0 + warp * 1.4 + t * 0.30, dir.y * 5.0 - t * 0.20));
    let c2 = value_noise(vec2<f32>(dir.z * 6.5 - warp * 1.2 - t * 0.24, (dir.x + dir.y) * 5.5 + t * 0.18));
    let caust = smoothstep(0.46, 0.94, c1 * 0.55 + c2 * 0.45);
    water_col += vec3<f32>(0.15, 0.50, 0.72) * caust * (0.42 + 0.58 * depth_grad);
    let top_glow = pow(max(dir.y, 0.0), 2.2);
    water_col += vec3<f32>(0.20, 0.58, 0.80) * top_glow * 0.52;
    return water_col;
}

fn void_hash3(p: vec3<f32>) -> f32 {
    let q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yxz + 33.33);
    return fract((r.x + r.y) * r.z);
}

fn void_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(
        mix(void_hash3(i), void_hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x),
        mix(void_hash3(i + vec3<f32>(0.0, 1.0, 0.0)), void_hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x),
        u.y,
    );
    let b = mix(
        mix(void_hash3(i + vec3<f32>(0.0, 0.0, 1.0)), void_hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x),
        mix(void_hash3(i + vec3<f32>(0.0, 1.0, 1.0)), void_hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x),
        u.y,
    );
    return mix(a, b, u.z);
}

// Ciel du Néant purement 3D isotrope (identique à `void_sky` des Pierres du Néant, zéro couture d'horizon)
fn void_crystal_sky(dir: vec3<f32>, t: f32) -> vec3<f32> {
    var col = vec3<f32>(0.006, 0.002, 0.018);
    let drift = vec3<f32>(t * 0.03, t * 0.017, -t * 0.021);
    let mist = void_noise3(dir * 3.0 + drift) * 0.6 + void_noise3(dir * 7.0 - drift) * 0.4;
    col += vec3<f32>(0.12, 0.025, 0.25) * pow(mist, 2.75);

    // Vrilles améthyste / bleu abyssal continues en 3D sans aucune discontinuité sur dir.y
    let swirl = void_noise3(dir * 2.2 - vec3<f32>(t * 0.04, -t * 0.02, t * 0.03));
    let wisp = smoothstep(0.46, 0.88, swirl * 0.6 + mist * 0.4);
    col += vec3<f32>(0.08, 0.02, 0.18) * wisp * 0.55;
    col += vec3<f32>(0.02, 0.05, 0.14) * smoothstep(0.62, 0.94, swirl) * 0.35;

    // Éclairs sourds intermittents en 3D (enveloppe sphérique douce, zéro bord de cellule carré)
    let p_bolt = dir * 4.5;
    let b_cell = floor(p_bolt);
    let bh = void_hash3(b_cell + floor(t * 0.22));
    let bt = fract(t * 0.22 + void_hash3(b_cell + 7.0));
    let b_radial = pow(max(0.0, 1.0 - length(p_bolt - (b_cell + 0.5)) * 2.05), 2.2);
    let bolt = pow(max(0.0, sin(bt * 3.14159)), 24.0) * smoothstep(0.86, 0.98, bh) * b_radial;
    col += vec3<f32>(0.28, 0.14, 0.52) * bolt * 0.65;

    // Étoiles sphériques 3D en deux plans (zéro bande d'horizon)
    for (var k = 0; k < 2; k++) {
        let scale = select(90.0, 45.0, k == 0);
        let p = dir * scale;
        let cell = floor(p);
        let h = void_hash3(cell + f32(k) * 17.0);
        if (h > 0.935) {
            let star = cell + 0.5 + (vec3<f32>(void_hash3(cell + 3.1), void_hash3(cell + 7.7), void_hash3(cell + 11.3)) - 0.5) * 0.5;
            let d = length(p - star);
            let twinkle = 0.6 + 0.4 * sin(t * (2.0 + h * 5.0) + h * 40.0);
            let tint = mix(vec3<f32>(0.75, 0.6, 1.0), vec3<f32>(0.92, 0.96, 1.0), h);
            col += tint * (1.0 - smoothstep(0.0, 0.24, d)) * twinkle * select(1.0, 1.9, k == 0);
        }
    }
    return col;
}

@fragment
fn fs_void_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far_world = u.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let dir = normalize(far_world.xyz / max(far_world.w, 1e-5) - u.camera_pos.xyz);
    let t = u.camera_pos.w;

    // Chambre du miroir sous la Fontaine : sanctuaire aquatique saphir profond aux caustiques organiques douces
    if (u.fx_params.z > 0.99) {
        let water_col = sample_mirror_sanctuary(dir, t) + vec3<f32>(1.0, 0.92, 0.82) * u.ambient_params.w;
        return vec4<f32>(water_col, 1.0);
    }

    var col = void_crystal_sky(dir, t);

    // Halo lointain vers +Z uniquement une fois la Brèche ouverte
    if (u.fx_params.y > 0.01) {
        let rift_dir = normalize(vec3<f32>(0.0, 0.05, 1.0));
        let rift_align = max(dot(dir, rift_dir), 0.0);
        col += vec3<f32>(0.62, 0.32, 0.12) * pow(rift_align, 22.0) * 0.62 * u.fx_params.y;
    }

    // Onde fluide de plongée/sortie Fontaine (sans quadrillage)
    let dive_blend = clamp(max(u.fx_params.z, u.fx_params.x * 0.88), 0.0, 1.0);
    if (dive_blend > 0.005) {
        col = mix(col, sample_mirror_sanctuary(dir, t), dive_blend);
    }

    col += vec3<f32>(1.0, 0.92, 0.82) * u.ambient_params.w;
    return vec4<f32>(col, 1.0);
}

struct MeshIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) emissive: f32,
};

struct MeshOut {
    @invariant @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) eye_rel: vec3<f32>,
    @location(4) emissive: f32,
};

@vertex
fn vs_void_mesh(in: MeshIn) -> MeshOut {
    var out: MeshOut;
    out.world_pos = in.position;
    out.eye_rel = in.position - u.camera_pos.xyz;
    out.clip_pos = u.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    out.uv = in.uv;
    out.emissive = in.emissive;
    return out;
}

fn facet_normal(eye_rel: vec3<f32>, to_eye: vec3<f32>) -> vec3<f32> {
    let raw = cross(dpdx(eye_rel), dpdy(eye_rel));
    let len = length(raw);
    if (len < 1e-6) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    let n = raw / len;
    return select(n, -n, dot(n, to_eye) < 0.0);
}

fn sample_albedo(uv: vec2<f32>, vcol: vec4<f32>) -> vec4<f32> {
    if (uv.x < 0.0) {
        return vcol;
    }
    let texel = textureSample(diffuse_tex, diffuse_sampler, uv);
    return vec4<f32>(texel.rgb * vcol.rgb, texel.a * vcol.a);
}

fn compute_void_lighting(world_pos: vec3<f32>, n: vec3<f32>, to_eye: vec3<f32>, albedo: vec3<f32>, emissive: f32) -> vec3<f32> {
    let key_dir = normalize(vec3<f32>(0.36, 0.88, -0.32));
    let fill_dir = normalize(vec3<f32>(-0.52, -0.25, 0.72));
    let ndl = max(dot(n, key_dir), 0.0);
    let half_lambert = pow(clamp(dot(n, key_dir) * 0.5 + 0.5, 0.0, 1.0), 1.35);
    let bounce = max(dot(n, fill_dir), 0.0) * 0.24;
    let rim_fresnel = pow(1.0 - abs(dot(n, to_eye)), 2.2) * 0.34;
    let half_v = normalize(key_dir + to_eye);
    let spec = pow(max(dot(n, half_v), 0.0), 24.0) * 0.14;

    var light = u.ambient_params.rgb * (0.78 + 0.28 * (n.y * 0.5 + 0.5))
        + vec3<f32>(0.68, 0.74, 0.96) * mix(half_lambert, ndl, 0.45) * 0.72
        + vec3<f32>(0.32, 0.26, 0.58) * bounce
        + vec3<f32>(0.48, 0.38, 0.92) * rim_fresnel;

    for (var i: i32 = 0; i < 8; i++) {
        if (u.light_color[i].w > 0.5) {
            let to_l = u.light_pos[i].xyz - world_pos;
            let dist = length(to_l);
            let range = max(u.light_pos[i].w, 0.1);
            if (dist < range) {
                let atten = pow(clamp(1.0 - dist / range, 0.0, 1.0), 1.55);
                let l_dir = select(vec3<f32>(0.0, 1.0, 0.0), to_l / dist, dist > 1e-4);
                let diff = 0.40 + 0.60 * max(dot(n, l_dir), 0.0);
                light += u.light_color[i].rgb * atten * diff;
            }
        }
    }

    var lit = albedo * light + vec3<f32>(0.55, 0.52, 0.85) * spec + albedo * emissive;
    let eye_dist = length(u.camera_pos.xyz - world_pos);
    let fog = smoothstep(105.0, 270.0, eye_dist) * (1.0 - clamp(emissive * 0.42, 0.0, 0.92));
    lit = mix(lit, vec3<f32>(0.045, 0.020, 0.105), fog * 0.65);

    // Voile aquatique organique et doux si caméra en plongée
    if (u.fx_params.x > 0.01) {
        let n = value_noise(world_pos.xz * 0.55 + vec2<f32>(u.camera_pos.w * 0.45, -u.camera_pos.w * 0.35));
        lit = mix(lit, vec3<f32>(0.06, 0.30, 0.48) * (0.78 + 0.35 * n), u.fx_params.x * 0.45);
    }

    lit += vec3<f32>(1.0, 0.94, 0.84) * u.ambient_params.w;
    return lit;
}

@fragment
fn fs_void_depth(in: MeshOut) -> @location(0) vec4<f32> {
    let albedo = sample_albedo(in.uv, in.color);
    if (albedo.a < 0.05) {
        discard;
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_void_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    if (in.world_pos.y < u.fx_params.w) {
        discard;
    }
    let albedo = sample_albedo(in.uv, in.color);
    if (albedo.a < 0.1) {
        discard;
    }
    let to_eye = normalize(u.camera_pos.xyz - in.world_pos);
    let n = facet_normal(in.eye_rel, to_eye);
    let lit = compute_void_lighting(in.world_pos, n, to_eye, albedo.rgb, in.emissive);
    return vec4<f32>(lit, 1.0);
}

@fragment
fn fs_void_ethereal(in: MeshOut) -> @location(0) vec4<f32> {
    let albedo = sample_albedo(in.uv, in.color);
    if (albedo.a < 0.05) {
        discard;
    }
    let to_eye = normalize(u.camera_pos.xyz - in.world_pos);
    let n = facet_normal(in.eye_rel, to_eye);
    let fresnel = pow(1.0 - abs(dot(n, to_eye)), 1.45);
    let key_dir = normalize(vec3<f32>(0.35, 0.85, -0.35));
    let shade = 0.65 + 0.35 * clamp(dot(n, key_dir) * 0.5 + 0.5, 0.0, 1.0);
    let scan = 0.90 + 0.10 * sin(floor(in.world_pos.y * 20.0) * 1.3 - u.camera_pos.w * 4.0);
    // Effet spectral lumineux et modelé : garde le volume et le contour sans laisser d'ombres sombres sur le dos
    let luma = dot(albedo.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let spectral = mix(vec3<f32>(luma * 0.45 + 0.46) * in.color.rgb, albedo.rgb * 1.05 + vec3<f32>(0.18), 0.30);
    let base = spectral * shade * scan * (0.68 + in.emissive * 0.65)
        + mix(vec3<f32>(0.55, 0.92, 1.0), in.color.rgb, 0.40) * fresnel * (1.05 + in.emissive * 0.40);
    let alpha = clamp(albedo.a * (0.66 + fresnel * 0.28), 0.28, 0.94);
    var final_rgb = base + vec3<f32>(1.0, 0.94, 0.84) * u.ambient_params.w;
    if (u.fx_params.x > 0.01) {
        final_rgb = mix(final_rgb, vec3<f32>(0.22, 0.72, 0.95), u.fx_params.x * 0.5);
    }
    return vec4<f32>(final_rgb, alpha);
}

// Effets personnalisés des statues (vent directionnel, explosions, flammes & fumées sombres) : couleurs pures et alpha lisse
@fragment
fn fs_void_fx(in: MeshOut) -> @location(0) vec4<f32> {
    let albedo = sample_albedo(in.uv, in.color);
    if (albedo.a < 0.02) {
        discard;
    }
    var rgb = albedo.rgb * (0.78 + in.emissive);
    rgb += vec3<f32>(1.0, 0.94, 0.84) * u.ambient_params.w;
    return vec4<f32>(rgb, albedo.a);
}

// Surface de la Fontaine des Âmes : miroir planaire réel avec rides organiques et Fresnel
@fragment
fn fs_void_mirror_water(in: MeshOut) -> @location(0) vec4<f32> {
    let t = u.camera_pos.w;
    let to_eye = normalize(u.camera_pos.xyz - in.world_pos);
    let clip = u.view_proj * vec4<f32>(in.world_pos, 1.0);
    let ndc = clip.xy / max(clip.w, 1e-4);

    // Rides organiques subtiles sur la nappe d'eau
    let p = in.world_pos.xz;
    let nx = value_noise(p * 2.4 + vec2<f32>(t * 0.75, -t * 0.55)) - 0.5;
    let nz = value_noise(p * 2.9 + vec2<f32>(-t * 0.62, t * 0.82)) - 0.5;
    let ripple = vec2<f32>(nx, nz) * 0.014;
    let refl_uv = clamp(vec2<f32>(ndc.x * 0.5 + 0.5, ndc.y * 0.5 + 0.5) + ripple, vec2<f32>(0.004), vec2<f32>(0.996));
    let refl = textureSample(diffuse_tex, diffuse_sampler, refl_uv).rgb;

    let fresnel = clamp(0.66 + 0.30 * pow(1.0 - max(to_eye.y, 0.0), 2.0), 0.0, 0.96);
    let water_tint = vec3<f32>(0.025, 0.13, 0.25);
    let caust = smoothstep(0.55, 0.96, value_noise(p * 1.9 + vec2<f32>(t * 0.35, t * 0.25)));
    var col = mix(water_tint, refl * vec3<f32>(0.96, 1.02, 1.08), fresnel);
    col += vec3<f32>(0.10, 0.38, 0.55) * caust * 0.22;
    col += vec3<f32>(1.0, 0.94, 0.84) * u.ambient_params.w;
    return vec4<f32>(col, in.color.a);
}

// Surface optique de la Brèche : vraie fenêtre planétaire en direct + réfraction de bord + lentille + prisme RGB + Fresnel irisé
@fragment
fn fs_void_portal(in: MeshOut) -> @location(0) vec4<f32> {
    let t = u.camera_pos.w;
    let open = clamp(in.color.a, 0.0, 1.0);
    if (open <= 0.01) {
        discard;
    }
    let edge_t = clamp(in.color.r, 0.0, 1.0);
    let prox = clamp(in.emissive, 0.0, 1.0);
    let to_eye = normalize(u.camera_pos.xyz - in.world_pos);
    let n = facet_normal(in.eye_rel, to_eye);

    let clip = u.view_proj * vec4<f32>(in.world_pos, 1.0);
    let ndc = clip.xy / max(clip.w, 1e-4);
    let base_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);

    // 1. Ondulation fluide croissante vers le bord (centre cristallin pour lire le terrain planétaire)
    let flow_spd = 1.0 + prox * 0.9;
    let w1 = value_noise(in.uv * 4.8 + vec2<f32>(t * 0.55 * flow_spd, -t * 0.42 * flow_spd)) - 0.5;
    let w2 = value_noise(in.uv * 7.2 + vec2<f32>(-t * 0.48 * flow_spd, t * 0.62 * flow_spd)) - 0.5;
    let refract_amp = mix(0.0018, 0.022, smoothstep(0.32, 1.0, edge_t)) * (1.0 + prox * 0.75);

    // 2. Légère lentille gravitationnelle périphérique
    let radial_dir = normalize(in.uv - vec2<f32>(0.5, 0.42) + vec2<f32>(1e-4, 0.0));
    let lens = radial_dir * (smoothstep(0.62, 1.0, edge_t) * 0.022);
    let p_uv = clamp(base_uv + vec2<f32>(w1, w2) * refract_amp - lens, vec2<f32>(0.002), vec2<f32>(0.998));

    // 3. Aberration chromatique (RGB split) uniquement en périphérie
    let split = radial_dir * (0.010 * smoothstep(0.45, 1.0, edge_t) * (1.0 + prox * 0.5));
    let cr = textureSample(diffuse_tex, diffuse_sampler, clamp(p_uv + split, vec2<f32>(0.002), vec2<f32>(0.998))).r;
    let cg = textureSample(diffuse_tex, diffuse_sampler, p_uv).g;
    let cb = textureSample(diffuse_tex, diffuse_sampler, clamp(p_uv - split, vec2<f32>(0.002), vec2<f32>(0.998))).b;
    var col = vec3<f32>(cr, cg, cb);

    // 4. Veines énergétiques de surface et Fresnel irisé violet/or aux bords et angles rasants
    let fresnel = pow(1.0 - abs(dot(n, to_eye)), 2.2);
    let edge_glow = smoothstep(0.68, 1.0, edge_t);
    let vein_n = value_noise(in.uv * 9.5 + vec2<f32>(t * 0.65, -t * 0.52) + vec2<f32>(w1, w2) * 1.8);
    let vein = smoothstep(0.70, 0.94, vein_n) * (0.10 + 0.35 * edge_t);
    let irid = mix(vec3<f32>(0.68, 0.36, 1.0), vec3<f32>(1.0, 0.80, 0.42), 0.5 + 0.5 * sin(edge_t * 5.0 - t * 2.2));
    col += irid * (fresnel * 0.42 + edge_glow * 0.55 + vein * 0.38) * open;
    col += vec3<f32>(1.0, 0.94, 0.84) * u.ambient_params.w;

    return vec4<f32>(col, open);
}
