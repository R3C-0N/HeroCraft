// =========================================================================
// HeroCraft - Pluie et neige (precipitation.rs)
// Une instance par colonne de blocs autour du joueur, `drops` gouttes par instance (6 sommets
// chacune, 12 quand la pluie éclabousse). La chute est calculée ici à partir du temps : chaque
// goutte tombe en boucle du haut du volume jusqu'au dessus de sa colonne (toit, feuillage, sol),
// où elle disparaît dans une éclaboussure (une gerbe au sol, un rond sur l'eau).
// Pluie : traits fins étirés dans le sens de la chute ; neige : flocons qui ondulent en tombant ;
// sable d'une tempête et neige d'un blizzard : grains et flocons chassés par le vent.
// Neige au sol : une couche posée sur le dessus de chaque colonne (`vs_snow_layer`).
// =========================================================================

#import herocraft::common::{camera, flatten_point, weather_veil, weather_veil_light}
#import herocraft::atmosphere::{sky_light, sun_light_at}

struct Precip {
    // Verticale au joueur (xyz), temps en secondes (w)
    up: vec4<f32>,
    // Est local (xyz), force de l'averse (w)
    east: vec4<f32>,
    // Nord local (xyz), part de neige (w)
    north: vec4<f32>,
    // x : taille d'un bloc, y : rayon des pieds, z : vent (dérive par bloc de chute), w : gouttes
    params: vec4<f32>,
    // x : sable, y : blizzard, z : épaisseur de la neige au sol (blocs), w : éclaboussures
    extra: vec4<f32>,
};

@group(1) @binding(0) var<uniform> precip: Precip;

const ABOVE_BLOCKS: f32 = 16.0;
const BELOW_BLOCKS: f32 = 10.0;
const RADIUS_BLOCKS: f32 = 20.0;
// Durée d'une éclaboussure, en secondes
const SPLASH_SECONDS: f32 = 0.22;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    // Opacité (fondu au bord du volume et près de l'œil)
    @location(1) alpha: f32,
    // Coordonnées dans le quadrilatère (-1 à 1)
    @location(2) quad: vec2<f32>,
    // x : 0 goutte ou flocon, 1 gerbe au sol, 2 rond sur l'eau ; y : âge de l'éclaboussure (0 à 1)
    @location(3) splash: vec2<f32>,
    // Ce qu'est cette particule : x = flocon (0 ou 1), y = grain de sable (0 ou 1)
    @location(4) mode: vec2<f32>,
};

fn hash(n: u32) -> f32 {
    var x = n * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x) / 4294967295.0;
}

fn quad_corner(corner: u32) -> vec2<f32> {
    var q = vec2<f32>(-1.0, -1.0);
    switch corner {
        case 1u: { q = vec2<f32>(1.0, -1.0); }
        case 2u: { q = vec2<f32>(1.0, 1.0); }
        case 3u: { q = vec2<f32>(-1.0, -1.0); }
        case 4u: { q = vec2<f32>(1.0, 1.0); }
        case 5u: { q = vec2<f32>(-1.0, 1.0); }
        default: {}
    }
    return q;
}

fn hidden_vertex() -> vec4<f32> {
    return vec4<f32>(0.0, 0.0, -1.0, 1.0);
}

@vertex
fn vs_precip(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
    @location(0) column: vec4<f32>,
    @location(1) side_u: vec4<f32>,
    @location(2) side_v: vec4<f32>,
) -> VertexOutput {
    var out: VertexOutput;
    let per_drop = select(6u, 12u, precip.extra.w > 0.5);
    let drop = vi / per_drop;
    let corner = vi % 6u;
    let is_splash = (vi % per_drop) >= 6u;
    let block = precip.params.x;
    let feet_r = precip.params.y;
    let seed = ii * 16u + drop;
    let r0 = hash(seed * 3u);
    let r1 = hash(seed * 3u + 1u);
    let r2 = hash(seed * 3u + 2u);
    // Chaque particule est tout entière goutte, flocon ou grain de sable, et garde sa vitesse : la
    // part de chacun change d'une particule à l'autre quand le temps tourne. Une vitesse mêlée
    // qui varie ferait sauter la phase de chute (temps × vitesse) et remonter les gouttes.
    let dust = select(0.0, 1.0, hash(seed * 7u + 101u) < precip.extra.x);
    let snow_flake = select(0.0, 1.0, hash(seed * 7u + 102u) < precip.north.w) * (1.0 - dust);
    let blizzard = select(0.0, 1.0, hash(seed * 7u + 103u) < precip.extra.y) * snow_flake;
    // Flocons, et grains de sable : des points qui flottent plutôt que des traits
    let snow = max(snow_flake, dust);
    out.mode = vec2<f32>(snow_flake, dust);

    // Chute en boucle dans le volume : du haut (au-dessus des pieds) au bas (en dessous)
    let top_r = feet_r + ABOVE_BLOCKS * block;
    let span = (ABOVE_BLOCKS + BELOW_BLOCKS) * block;
    var speed_blocks = mix(13.0 + 4.0 * r2, 1.5 + 0.8 * r2, snow_flake) * (1.0 + 2.2 * blizzard);
    speed_blocks = mix(speed_blocks, 2.0 + 1.5 * r2, dust);
    let t = precip.up.w;
    let fall = fract(r0 + t * speed_blocks * block / span);
    let dir = column.xyz;
    let bottom = max(column.w, top_r - span);

    // Éclaboussure : de l'instant où la goutte touche le dessus de sa colonne à un peu après
    if (is_splash) {
        let fall_hit = (top_r - column.w) / span;
        let duration = SPLASH_SECONDS * speed_blocks * block / span;
        let age = (fall - fall_hit) / duration;
        let fallen_blocks = (top_r - column.w) / block;
        let offset_e = (r1 - 0.5) + precip.params.z * (fallen_blocks - ABOVE_BLOCKS);
        let offset_n = r2 - 0.5;
        let ground = dir * column.w + (precip.east.xyz * offset_e + precip.north.xyz * offset_n) * block;
        let to_eye = camera.camera_pos - ground;
        let eye_dist = length(to_eye);
        let horizontal = length(to_eye - precip.up.xyz * dot(to_eye, precip.up.xyz)) / block;
        out.alpha = (1.0 - smoothstep(RADIUS_BLOCKS - 8.0, RADIUS_BLOCKS - 1.0, horizontal)) * smoothstep(0.3 * block, 1.0 * block, eye_dist);
        out.alpha *= clamp(precip.params.w - f32(drop), 0.0, 1.0);
        let q = quad_corner(corner);
        out.quad = q;
        let water = side_u.w > 0.5;
        var p = ground;
        if (water) {
            // Un rond qui s'élargit à plat sur l'eau
            let radius = (0.08 + 0.45 * clamp(age, 0.0, 1.0)) * block;
            p = ground + (normalize(side_u.xyz) * q.x + normalize(side_v.xyz) * q.y) * radius + dir * 0.02 * block;
            out.splash = vec2<f32>(2.0, age);
        } else {
            // Une petite gerbe debout, face à l'œil
            let view = to_eye / max(eye_dist, 1e-6);
            let across = normalize(cross(dir, view) + vec3<f32>(1e-6));
            p = ground + across * (q.x * 0.12 * block) + dir * ((q.y * 0.5 + 0.5) * 0.16 * block + 0.01 * block);
            out.splash = vec2<f32>(1.0, age);
        }
        out.world_pos = p;
        out.clip_position = camera.view_proj * vec4<f32>(flatten_point(p).pos, 1.0);
        let off = snow > 0.5 || age < 0.0 || age > 1.0 || column.w >= top_r || column.w <= top_r - span || out.alpha <= 0.001;
        if (off) {
            out.clip_position = hidden_vertex();
        }
        return out;
    }

    let r = top_r - fall * span;
    // Arrêtée par le dessus de la colonne, ou hors du volume : rien
    let hidden = r < bottom || column.w >= top_r;

    // Place dans la colonne, dérive du vent depuis le haut, ondulation des flocons (moins chassés
    // par le vent, plus ils ondulent)
    let fallen_blocks = (top_r - r) / block;
    let calm = 1.0 - max(dust, blizzard);
    let sway = snow * 0.35 * calm * sin(t * (1.1 + r1) + r0 * 40.0);
    let offset_e = (r1 - 0.5) + precip.params.z * (fallen_blocks - ABOVE_BLOCKS) + sway;
    let offset_n = (r2 - 0.5) + snow * 0.25 * cos(t * (0.9 + r2) + r1 * 30.0) + dust * 0.4 * sin(t * 3.0 + r0 * 20.0);
    let center = dir * r + (precip.east.xyz * offset_e + precip.north.xyz * offset_n) * block;

    // Fondu au bord du carré de colonnes, et tout près de l'œil (un trait énorme sinon)
    let to_eye = camera.camera_pos - center;
    let eye_dist = length(to_eye);
    let horizontal = length(to_eye - precip.up.xyz * dot(to_eye, precip.up.xyz)) / block;
    out.alpha = (1.0 - smoothstep(RADIUS_BLOCKS - 6.0, RADIUS_BLOCKS - 0.5, horizontal)) * smoothstep(0.25 * block, 1.2 * block, eye_dist);
    // Moins de gouttes visibles entre deux paliers : la force fait varier la transparence
    out.alpha *= clamp(precip.params.w - f32(drop), 0.0, 1.0);

    // Quadrilatère : un trait le long de la chute (pluie), un carré face à l'œil (neige, sable),
    // un peu étiré par le vent du blizzard
    let fall_axis = normalize(precip.up.xyz - precip.east.xyz * precip.params.z);
    let view = to_eye / max(eye_dist, 1e-6);
    let across = normalize(cross(fall_axis, view) + vec3<f32>(1e-6));
    let flake_up = normalize(cross(view, across));
    var half_len = mix(0.42, 0.045, snow) * (1.0 + 1.5 * blizzard);
    var half_wid = mix(0.014, 0.045, snow);
    half_len = mix(half_len, 0.03, dust);
    half_wid = mix(half_wid, 0.022, dust);
    let along_axis = mix(fall_axis, flake_up, snow * (1.0 - blizzard));
    let q = quad_corner(corner);
    let p = center + across * (q.x * half_wid * block) + along_axis * (q.y * half_len * block);
    out.world_pos = p;
    out.quad = q;
    out.splash = vec2<f32>(0.0, 0.0);
    out.clip_position = camera.view_proj * vec4<f32>(flatten_point(p).pos, 1.0);
    if (hidden || out.alpha <= 0.001) {
        out.clip_position = hidden_vertex();
    }
    return out;
}

// Lumière qui éclaire gouttes, flocons et éclaboussures : celle du ciel, un peu la Lune la nuit,
// et l'éclair
fn precip_light(world_pos: vec3<f32>) -> vec3<f32> {
    let up = normalize(world_pos);
    let sun = normalize(camera.light_dir);
    let sky = sky_light(world_pos, up, sun);
    let night = vec3<f32>(0.035, 0.045, 0.07) * camera.lighting_params.z;
    let flash = vec3<f32>(1.6, 1.7, 2.0) * camera.weather.w;
    // Ils renvoient la lumière diffuse du ciel, sans teinte propre
    let sky_level = dot(sky, vec3<f32>(0.3, 0.5, 0.2));
    return vec3<f32>(sky_level * 1.1) + night + flash;
}

@fragment
fn fs_precip(in: VertexOutput) -> @location(0) vec4<f32> {
    let light = precip_light(in.world_pos);
    let dust = precip.extra.x;
    if (in.splash.x > 1.5) {
        // Rond sur l'eau : un anneau fin qui s'élargit et s'efface
        let d = length(in.quad);
        // Rond sur l'eau : un front net suivi de deux anneaux plus faibles
        var ring = 0.0;
        for (var k = 0; k < 3; k = k + 1) {
            let r = 0.92 - 0.22 * f32(k);
            ring = max(ring, (1.0 - smoothstep(0.0, 0.045, abs(d - r))) * (1.0 - 0.3 * f32(k)));
        }
        let alpha = in.alpha * ring * (1.0 - in.splash.y) * 0.85;
        return vec4<f32>(vec3<f32>(0.85, 0.9, 1.0) * light * 1.6, alpha);
    }
    if (in.splash.x > 0.5) {
        // Gerbe : quelques gouttelettes jaillies en couronne, qui montent puis retombent
        let a = clamp(in.splash.y, 0.0, 1.0);
        var shape = 0.0;
        for (var k = 0; k < 5; k = k + 1) {
            let side = f32(k - 2) / 2.0;
            let x = side * (0.25 + 0.6 * a);
            let y = -1.0 + 1.7 * sin(3.14159 * a) * (1.0 - 0.45 * abs(side));
            let d = length((in.quad - vec2<f32>(x, y)) * vec2<f32>(1.0, 0.85));
            shape = max(shape, 1.0 - smoothstep(0.05, 0.11, d));
        }
        let alpha = in.alpha * shape * (1.0 - a * a) * 0.7;
        return vec4<f32>(vec3<f32>(0.85, 0.9, 1.0) * light * 1.6, alpha);
    }
    let flake = in.mode.x;
    let grain = in.mode.y;
    let snow = max(flake, grain);
    // Dans le voile d'un blizzard ou d'une tempête de sable, flocons et grains sont aussi clairs
    // que l'air qui les entoure : jamais des taches sombres
    let gale = max(dust, precip.extra.y);
    let lit = max(light, vec3<f32>(weather_veil_light() * 1.1 * gale));
    // Flocon rond, trait de pluie plus dense au milieu
    let d = length(in.quad);
    let shape = mix(1.0 - abs(in.quad.x), 1.0 - smoothstep(0.4, 1.0, d), snow);
    var color = mix(vec3<f32>(0.62, 0.68, 0.78), vec3<f32>(1.0, 1.0, 1.0), flake);
    color = mix(color, vec3<f32>(0.78, 0.55, 0.30), grain);
    let alpha = in.alpha * shape * mix(0.5, 0.9, snow);
    return vec4<f32>(color * lit, alpha);
}

// --- Neige au sol ---

struct SnowOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

@vertex
fn vs_snow_layer(
    @builtin(vertex_index) vi: u32,
    @location(0) column: vec4<f32>,
    @location(1) side_u: vec4<f32>,
    @location(2) side_v: vec4<f32>,
) -> SnowOutput {
    var out: SnowOutput;
    let block = precip.params.x;
    let dir = column.xyz;
    let up = normalize(dir + vec3<f32>(1e-9));
    let u = normalize(side_u.xyz + vec3<f32>(1e-9)) * 0.5 * block;
    let v = normalize(side_v.xyz + vec3<f32>(1e-9)) * 0.5 * block;
    let base = dir * column.w;

    // Épaisseur : celle de la neige tombée, qui s'amincit vers le bord du carré pour rejoindre
    // le relief seulement blanchi au-delà
    let to_eye = camera.camera_pos - base;
    let horizontal = length(to_eye - up * dot(to_eye, up)) / block;
    let height = precip.extra.z * (1.0 - smoothstep(RADIUS_BLOCKS - 7.0, RADIUS_BLOCKS - 0.5, horizontal)) * block;

    // Le dessus (0), puis les côtés +u, -u, +v, -v
    let face = vi / 6u;
    let q = quad_corner(vi % 6u);
    let a = q.x;
    let b = q.y * 0.5 + 0.5;
    var p = base;
    var n = up;
    switch face {
        case 0u: { p = base + u * q.x + v * q.y + up * height; n = up; }
        case 1u: { p = base + u + v * a + up * height * b; n = normalize(u); }
        case 2u: { p = base - u + v * a + up * height * b; n = -normalize(u); }
        case 3u: { p = base + v + u * a + up * height * b; n = normalize(v); }
        default: { p = base - v + u * a + up * height * b; n = -normalize(v); }
    }
    out.world_pos = p;
    out.normal = n;
    out.clip_position = camera.view_proj * vec4<f32>(flatten_point(p).pos, 1.0);
    // Ni sur l'eau, ni au-delà d'une arête du cube (colonne vide), ni trop mince pour se voir
    let off = side_u.w > 0.5 || length(dir) < 0.5 || column.w > 1e30 || height < 0.004 * block;
    if (off) {
        out.clip_position = hidden_vertex();
    }
    return out;
}

@fragment
fn fs_snow_layer(in: SnowOutput) -> @location(0) vec4<f32> {
    let sun = normalize(camera.light_dir);
    let n = normalize(in.normal);
    let up = normalize(in.world_pos);
    // Un peu de grain : la neige n'est pas un plâtre uni
    let cell = floor(in.world_pos / precip.params.x * 8.0);
    let grain = 0.94 + 0.06 * hash(u32(i32(cell.x) * 73856093 ^ i32(cell.y) * 19349663 ^ i32(cell.z) * 83492791));
    let ambient = sky_light(in.world_pos, n, sun) * 0.75;
    let direct = sun_light_at(in.world_pos, sun) * max(dot(n, sun), 0.0) * 0.7;
    let night = vec3<f32>(0.05, 0.065, 0.10) * camera.lighting_params.z;
    let flash = vec3<f32>(1.3, 1.4, 1.7) * camera.weather.w * (0.4 + 0.6 * max(dot(n, up), 0.0));
    // Les côtés reçoivent moins de ciel que le dessus
    let side = mix(0.8, 1.0, max(dot(n, up), 0.0));
    let color = vec3<f32>(0.90, 0.93, 0.98) * grain * ((ambient + direct + night) * side + flash);
    let dist = length(camera.camera_pos - in.world_pos);
    return vec4<f32>(weather_veil(color, dist), 1.0);
}
