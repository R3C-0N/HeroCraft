// =========================================================================
// HeroCraft - Terrain & Voxel Surface Shader (WGSL)
// - Éclairage Half-Lambert & normales géométriques nettes
// - Interpolation douce des couleurs et de l'Ambient Occlusion (AO)
// - Reflets spéculaires intenses de l'eau (Blinn-Phong + Fresnel) et scintillement de neige
// - Lumière du soleil et du ciel tirées de l'atmosphère physique (atmosphere.wgsl)
// - Perspective aérienne : diffusion et extinction de l'air entre la caméra et la surface
// - Dithered Cross-Fade (tramage stochastique Bayer 4x4) pour transitions LOD
// - Ombres portées du soleil (3 cascades, PCF) et ombres mouvantes des nuages
// - Textures des blocs : rapport à leur couleur moyenne, qui module la couleur du sommet
// =========================================================================

#import herocraft::common::{camera, flatten_point, rotate_by, screen_ndc, quantization_dither, void_veins, spell_light, vein_noise, vein_hash, weather_veil, pre_storm_tint, ground_uv, ground_axes, aurora_ambient, night_mist}
#import herocraft::atmosphere::{sun_light_at, sky_light, aerial_perspective_screen, apply_aerial_perspective, frozen_air}
#import herocraft::shadow::sun_visibility

// Textures des blocs (block_textures.rs) : une couche par texture, ses texels divisés par sa
// couleur moyenne (et par 4 pour tenir dans un octet), sa transparence découpée en 0 ou 1
@group(2) @binding(0) var block_textures: texture_2d_array<f32>;
@group(2) @binding(1) var block_sampler: sampler;
// Lumière des blocs qui éclairent, à pleine force (au pied d'une torche)
const TORCH_COLOR: vec3<f32> = vec3<f32>(1.0, 0.68, 0.38);
const TORCH_INTENSITY: f32 = 1.6;
// Éclat propre des faces d'un bloc qui éclaire (flamme, lanterne), qui les fait briller la nuit
const EMISSIVE_GLOW: f32 = 0.8;

// Rang d'une face sans texture (NO_TEXTURE)
const NO_TEXTURE: u32 = 0xFFFFu;
// Genre de végétation de chaque couche (block_textures.rs, `foliage_classes`), 2 bits par couche :
// 0 = autre, 1 = feuillus, 2 = conifères, 3 = herbe. Les saisons les colorent. Puis, à partir du
// 256e mot, 1 bit par couche : texture d'une plante (herbes, fleurs, cultures), qui plie au vent.
@group(2) @binding(2) var<uniform> foliage: array<vec4<u32>, 96>;
const FOLIAGE_DECIDUOUS: u32 = 1u;
const FOLIAGE_CONIFER: u32 = 2u;
const FOLIAGE_GRASS: u32 = 3u;

fn foliage_class(layer: u32) -> u32 {
    if (layer >= 4096u) {
        return 0u;
    }
    let word = layer / 16u;
    let bits = foliage[word / 4u][word % 4u];
    return (bits >> ((layer % 16u) * 2u)) & 3u;
}

fn is_plant_layer(layer: u32) -> bool {
    if (layer >= 4096u) {
        return false;
    }
    let word = 256u + layer / 32u;
    return ((foliage[word / 4u][word % 4u] >> (layer % 32u)) & 1u) == 1u;
}

// Le vent fait plier les plantes (le haut seulement) et frémir les feuillages, d'autant plus qu'il
// forcit : un balancement lent, et des rafales qui passent d'un bloc à l'autre
fn wind_sway(position: vec3<f32>, layer: u32, v: f32) -> vec3<f32> {
    let wind = camera.weather_misc.y;
    if (layer >= 4096u || wind <= 0.0) {
        return vec3<f32>(0.0);
    }
    let kind = foliage_class(layer);
    let plant = is_plant_layer(layer);
    if (!plant && kind != FOLIAGE_DECIDUOUS && kind != FOLIAGE_CONIFER) {
        return vec3<f32>(0.0);
    }
    let block = camera.scales.y;
    let up = normalize(position);
    var across = cross(up, vec3<f32>(0.31, 0.12, 0.94));
    across = across / max(length(across), 1e-4);
    let along = cross(across, up);
    let p = position / block;
    let t = camera.weather_misc.z;
    let speed = 1.3 + 2.6 * wind;
    let gust = 0.6 + 0.4 * sin(t * 0.7 + dot(p, vec3<f32>(0.11, 0.07, 0.09)));
    let wave = sin(t * speed + dot(p, vec3<f32>(0.9, 0.6, 0.75)));
    let flutter = sin(t * speed * 2.3 + dot(p, vec3<f32>(2.1, 1.7, 2.6)));
    var amount = 0.0;
    if (plant) {
        // Pied fixe, tête qui plie
        amount = (0.03 + 0.16 * wind) * (1.0 - v);
    } else {
        amount = 0.012 + 0.05 * wind;
    }
    return (across * (wave * gust + 0.35 * flutter) + along * 0.4 * flutter) * amount * block;
}

// Ronds de pluie dans une flaque : chaque goutte laisse un train de trois ou quatre anneaux fins et
// serrés qui s'élargissent ensemble et s'effacent, et les ronds voisins se chevauchent. Les impacts
// tombent sur des cases d'un demi-bloc, chacune à son rythme, et l'on cherche dans les cases
// voisines pour que les anneaux débordent librement. Rend la pente de la surface (à ajouter à la
// normale) et la clarté des crêtes. `uv` en blocs, sur le plan du sol.
fn rain_ripples(uv: vec2<f32>, t: f32, rain: f32) -> vec3<f32> {
    var slope = vec2<f32>(0.0);
    var crest = 0.0;
    // Pixelisé, sur une grille deux fois plus fine que les textures (32 points par bloc), anneaux
    // nets d'un point
    let q = (floor(uv * 32.0) + vec2<f32>(0.5)) / 16.0;
    let base = floor(q);
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let cell = base + vec2<f32>(f32(i), f32(j));
            let h = vein_hash(vec3<f32>(cell, 3.0));
            // Toutes les cases ne reçoivent pas de goutte : d'autant plus qu'il pleut fort
            if (h > 0.25 + 0.75 * rain) {
                continue;
            }
            let period = 0.7 + 0.8 * h;
            let beat = t / period + h * 7.13;
            let phase = fract(beat);
            let n = floor(beat);
            let center = cell + vec2<f32>(fract(h * 13.7 + n * 0.318), fract(h * 29.3 + n * 0.571));
            let d_vec = q - center;
            let d = length(d_vec);
            let radius = 0.15 + phase * 1.1;
            let behind = radius - d;
            // Le train d'anneaux : un front net, puis quelques anneaux de plus en plus faibles
            let env = step(-0.03, behind) * (1.0 - smoothstep(0.3, 0.6, behind));
            let fade = floor((1.0 - phase) * (1.0 - phase) * 3.0 + 0.5) / 3.0 * env;
            let x = behind * 20.0;
            let wave = step(0.75, cos(x)) * fade;
            slope += d_vec / max(d, 1e-3) * sin(x) * fade;
            crest += max(wave, 0.0);
            // La goutte qui vient de tomber : un point clair au centre, le temps d'un éclair
            crest += step(d, 0.07) * step(phase, 0.12) * 1.5;
        }
    }
    return vec3<f32>(slope, min(crest, 1.5));
}

// Couleurs des saisons : rougeur d'automne et dépouillement d'hiver des feuillus, herbe qui jaunit
// puis brunit. Les tropiques n'ont presque pas de saisons. La lumière reste celle de la couleur
// d'origine (même luminance), seule la teinte change.
fn season_color(color: vec3<f32>, kind: u32, world_pos: vec3<f32>, greenness: f32) -> vec3<f32> {
    let up = normalize(world_pos);
    let strength = smoothstep(0.2, 0.68, abs(up.y));
    let north = up.y >= 0.0;
    let autumn = select(camera.season.z, camera.season.x, north) * strength;
    let winter = select(camera.season.w, camera.season.y, north) * strength;
    if (autumn + winter < 0.001) {
        return color;
    }
    let luma = dot(color, vec3<f32>(0.3, 0.59, 0.11));
    var out = color;
    if (kind == FOLIAGE_DECIDUOUS) {
        // Chaque arbre (cellule de 6 blocs) prend sa couleur : orange, rouge ou or
        let cell = vec3<i32>(floor(world_pos / (camera.scales.y * 6.0)));
        var h = u32(cell.x) * 73856093u ^ u32(cell.y) * 19349663u ^ u32(cell.z) * 83492791u;
        h = (h ^ (h >> 13u)) * 1274126177u;
        let pick = f32((h >> 8u) & 1023u) / 1023.0;
        var tint = vec3<f32>(1.0, 0.30, 0.05);
        if (pick < 0.35) {
            tint = vec3<f32>(0.85, 0.08, 0.04);
        } else if (pick > 0.72) {
            tint = vec3<f32>(1.0, 0.62, 0.08);
        }
        out = mix(out, tint * luma * 2.4, autumn * 0.95);
        out = mix(out, vec3<f32>(0.42, 0.33, 0.24) * luma * 2.3, winter * 0.85);
    } else if (kind == FOLIAGE_GRASS) {
        let amount = select(greenness, 1.0, greenness < 0.0);
        out = mix(out, vec3<f32>(0.80, 0.68, 0.30) * luma * 1.9, autumn * 0.45 * amount);
        out = mix(out, vec3<f32>(0.55, 0.45, 0.32) * luma * 2.0, winter * 0.55 * amount);
    } else if (kind == FOLIAGE_CONIFER) {
        out = out * (1.0 - 0.15 * winter);
    }
    return out;
}

// Deux tampons (planet_mesh.rs) : la position seule, que lisent aussi les passes d'ombre, puis
// les attributs tassés sur 8 bits
struct VertexInput {
    @location(0) position: vec3<f32>,
    // Normale (xyz) et opacité du sommet (w : fondu, verre ; négative pour un fondu sortant)
    @location(1) normal_alpha: vec4<f32>,
    // Racine carrée de la couleur (rgb) : plus de précision dans les tons sombres ; lumière des
    // torches et autres blocs qui éclairent (a, de 0 à 1)
    @location(2) color: vec4<f32>,
    // Rang de la texture (16 bits bas), puis u et v en seizièmes (8 bits chacun)
    @location(8) texture: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>, // Interpolation douce pour l'AO per-vertex
    @location(2) world_pos: vec3<f32>,
    // Du point vers la caméra, dans le repère vrai du point (planète aplatie : common.wgsl)
    @location(3) to_eye: vec3<f32>,
    // Directions du Soleil et de la Lune vues du point comme sur la planète aplatie : le relief
    // lointain est éclairé comme celui d'un monde presque plat. Tournées une fois par sommet.
    @location(4) light_dir: vec3<f32>,
    @location(5) moon_dir: vec3<f32>,
    @location(6) uv: vec2<f32>,
    @location(7) @interpolate(flat) texture_layer: u32,
    // Position par rapport à la caméra, pour la normale de la facette : la position absolue (à
    // ~400 unités du centre, un bloc en fait 0,077) n'a qu'une trentaine de millièmes de bloc de
    // précision en f32, et ses écarts d'un pixel à l'autre, bruités, faisaient vibrer la normale
    // de quelques degrés : des motifs moirés sur les faces que le soleil frôle
    @location(8) eye_rel: vec3<f32>,
    @location(9) block_light: f32,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    // Éclairage et ombres dans la vraie géométrie, dessin sur la planète aplatie
    let layer = in.texture & 0xFFFFu;
    let sway = wind_sway(in.position, layer, f32(in.texture >> 24u) / 16.0);
    let flat = flatten_point(in.position + sway);
    out.world_pos = in.position;
    out.eye_rel = in.position - camera.camera_pos;
    out.normal = in.normal_alpha.xyz;
    out.color = vec4<f32>(in.color.rgb * in.color.rgb, in.normal_alpha.w);
    out.to_eye = rotate_by(camera.camera_pos - flat.pos, -flat.rot);
    out.clip_position = camera.view_proj * vec4<f32>(flat.pos, 1.0);
    out.light_dir = rotate_by(normalize(camera.light_dir), -flat.rot);
    out.moon_dir = rotate_by(camera.moon.xyz, -flat.rot);
    out.texture_layer = in.texture & 0xFFFFu;
    out.block_light = in.color.a;
    out.uv = vec2<f32>(f32((in.texture >> 16u) & 0xFFu), f32(in.texture >> 24u)) / 16.0;
    return out;
}

// Matrice de tramage Bayer 4x4 normalisée [0.0, 1.0] pour transition douce stochastique
fn bayer4x4(pos: vec2<u32>) -> f32 {
    let bayer = array<f32, 16>(
        0.0 / 16.0,  8.0 / 16.0,  2.0 / 16.0, 10.0 / 16.0,
        12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0,  6.0 / 16.0,
        3.0 / 16.0, 11.0 / 16.0,  1.0 / 16.0,  9.0 / 16.0,
        15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0,  5.0 / 16.0
    );
    let x = pos.x % 4u;
    let y = pos.y % 4u;
    return bayer[y * 4u + x];
}

// Structure représentant la position et la phase de la Lune

// Calcule la position orbitale et la phase de la Lune en temps réel (identique au sky shader et renderer.rs)
// - Période orbitale : 21 minutes (1260 secondes)
// - Inclinaison orbitale lunaire : ~28.5° (0.497 rad)
// - Déphasage initial (+3.69 rad) pour garantir une pleine lune majestueuse dès la première nuit

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // 0. Texture du bloc, lue avant tout abandon de fragment (les dérivées des mipmaps l'exigent)
    let textured = in.texture_layer != NO_TEXTURE;
    let texel = textureSample(block_textures, block_sampler, in.uv, select(0u, in.texture_layer, textured));
    // Découpe : trous des feuillages, des fleurs et de l'échelle
    if (textured && texel.a < 0.5) {
        discard;
    }
    let texture_ratio = select(vec3<f32>(1.0), texel.rgb * 4.0, textured);

    // 1. Transition douce hybride par tramage stochastique (Dithered Cross-Fade)
    let alpha = in.color.a;
    if (abs(alpha) < 0.999) {
        let screen_coord = vec2<u32>(in.clip_position.xy);
        let dither = bayer4x4(screen_coord);
        if (alpha >= 0.0) {
            if (dither > alpha) {
                discard;
            }
        } else {
            let opacity = -alpha;
            if (dither <= (1.0 - opacity)) {
                discard;
            }
        }
    }

    // 2. Détection des types de matériaux selon la couleur du bloc/terrain
    // Eau : bathymétrie complète (lagons azur, bleu océan moyen et fosses abyssales sombres),
    // uniquement sur les surfaces sans texture (eau du terrain et relief océanique lointain)
    let is_water = !textured && in.color.b > in.color.r * 1.5 && in.color.r < 0.25;
    // Neige / Glace : haute luminance et équilibre des canaux
    let is_snow = in.color.r > 0.82 && in.color.g > 0.84 && in.color.b > 0.88;

    // Normale géométrique pure de la facette (style Voxel et Low-Poly franc et net pour le sol terrestre)
    let dpx = dpdx(in.eye_rel);
    let dpy = dpdy(in.eye_rel);
    let cross_norm = normalize(cross(dpx, dpy));
    // Orientée vers la caméra : la face visible d'un solide regarde toujours l'observateur. La normale
    // de sommet n'est pas fiable sur les contremarches (parfois inversée, la face s'éclairait alors
    // côté opposé au soleil). L'eau garde la normale de sommet pour rester orientée vers le ciel.
    let facing_ref = select(in.to_eye, in.normal, is_water);
    let n_facet = select(cross_norm, -cross_norm, dot(cross_norm, facing_ref) < 0.0);

    // Normale sphérique continue idéale pour la surface de l'océan
    let n_sphere = normalize(in.world_pos);

    // Facteur d'altitude orbitale : transition fluide entre vue au sol et vue satellite (le même
    // pour tout l'écran, calculé une fois par image : renderer.rs, `orbit_factor`)
    let orbit_factor = camera.screen.w;

    // Pour l'eau : en vue satellite, on lisse les facettes des polygones en interpolant vers la normale sphérique,
    // garantissant un reflet spéculaire pur, doux et sans polygone visible.
    // Le sol terrestre (roche, herbe, terre, sable, neige) reste quant à lui 100% voxelisé et facetté (n_facet).
    let water_normal = normalize(mix(n_facet, n_sphere, orbit_factor));
    let n = select(n_facet, water_normal, is_water);

    // Soleil et Lune vus du point comme sur la planète aplatie (tournés dans le shader de sommet)
    let l = normalize(in.light_dir);
    let view_dir = normalize(in.to_eye);
    let h = normalize(l + view_dir);

    // 3. Détection des falaises et contremarches entre terrasses étagées (Approche B)
    // Sur un plateau horizontal, n_facet est presque colinéaire à n_sphere (verticality >= 0.88).
    // Sur un flanc de marche ou une falaise abrupte, n_facet s'incline fortement (verticality < 0.82).
    let verticality = dot(n_facet, n_sphere);
    let cliff_factor = clamp((0.88 - verticality) / 0.22, 0.0, 1.0) * orbit_factor;

    var base_color = in.color.rgb * texture_ratio;

    // Saisons : feuillages et herbe ; le relief lointain sans texture suit l'herbe là où il est vert
    if (!is_water) {
        let green = in.color.rgb;
        let greenness = clamp((green.g - max(green.r, green.b)) * 6.0, 0.0, 1.0);
        let kind = select(FOLIAGE_GRASS, foliage_class(in.texture_layer), textured);
        base_color = season_color(base_color, kind, in.world_pos, select(greenness, -1.0, textured));
    }

    // Météo : neige tombée sur le dessus des blocs, sol mouillé plus sombre, jusqu'à quelques
    // centaines de blocs du joueur (au-delà, le temps qu'il fait n'est plus le même)
    let blocks_away = length(in.to_eye) / camera.scales.y;
    let local_weather = 1.0 - smoothstep(600.0, 1400.0, blocks_away);
    let facing_up = smoothstep(0.7, 0.9, dot(n_facet, n_sphere));
    // Sol mouillé : des flaques par endroits, plus sombres et plus brillantes
    let wet = select(camera.weather.y * facing_up * local_weather * (1.0 - camera.weather.z), 0.0, is_water || is_snow);
    // Les flaques se forment dans les creux à mesure que le sol se mouille, et grandissent
    let block_pos = in.world_pos / camera.scales.y;
    let hollow = vein_noise(block_pos * 0.3);
    let fill = camera.weather.y;
    let puddle = smoothstep(0.70 - 0.20 * fill, 0.76 - 0.18 * fill, hollow) * smoothstep(0.15, 0.5, fill);
    // Avant les flaques, les premières gouttes tachent le sol, un peu plus sombres
    let ground = ground_uv(in.eye_rel);
    let drop_cell = floor(ground * 9.0);
    let drop_h = vein_hash(vec3<f32>(drop_cell, 5.0));
    // Taches éparses, chacune à sa place et de sa taille, qui se fondent dans le sol tout mouillé
    let drop_c = vec2<f32>(vein_hash(vec3<f32>(drop_cell, 6.0)), vein_hash(vec3<f32>(drop_cell, 7.0)));
    let drop_f = fract(ground * 9.0) - (vec2<f32>(0.5) + (drop_c - vec2<f32>(0.5)) * 0.5);
    let drop_r = 0.12 + 0.16 * drop_c.x;
    let drop_here = select(0.0, 1.0, drop_h < 0.35 * min(fill * 3.0, 1.0)) * (1.0 - smoothstep(0.5, 0.9, fill));
    let drop_spot = drop_here * (1.0 - smoothstep(drop_r * 0.7, drop_r, length(drop_f))) * (1.0 - puddle);
    if (!is_water) {
        base_color *= 1.0 - (0.22 + 0.2 * drop_spot) * wet;
        // Dans la flaque, une pellicule d'eau sombre où le ciel se reflète (plus bas)
        base_color = mix(base_color, base_color * 0.3, puddle * wet);
        base_color = mix(base_color, vec3<f32>(0.90, 0.93, 0.98), camera.weather.z * facing_up * local_weather);
    }

    // Si on est sur une falaise terrestre en vue orbitale :
    // On applique une roche minérale sombre avec fines strates rocheuses étagées
    if (!is_water && cliff_factor > 0.01) {
        let rock_strata = vec3<f32>(0.26, 0.24, 0.23); // Roche ardoise minérale sombre
        let alt_blocks = (length(in.world_pos) - camera.planet_radius) / camera.scales.y;
        // Micro-strates horizontales périodiques selon la hauteur des terrasses (6 blocs)
        let strata_band = sin(alt_blocks * (3.14159265 * 2.0 / 6.0));
        let strata_shading = 0.90 + strata_band * 0.12;
        let cliff_colored = rock_strata * strata_shading;

        // Ombrage de contact et accentuation de falaise
        base_color = mix(base_color, cliff_colored, cliff_factor * 0.85);
    }

    // 4. Éclairage solaire et nocturne (avec teintes chaudes au coucher et clair de lune dynamique)
    let sun_elevation = dot(n_sphere, l);
    let day_factor = clamp((sun_elevation + 0.08) / 0.24, 0.0, 1.0);
    let night_factor = 1.0 - day_factor;

    // Lumière du soleil arrivée au point à travers l'atmosphère : blanche à midi, dorée puis
    // orangée quand le trajet dans l'air s'allonge, nulle sous l'horizon
    let sun_color = sun_light_at(in.world_pos, l);

    // Multiplicateurs d'intensité interactifs pilotés par les sliders de l'interface
    let moon_slider = camera.lighting_params.x;      // Multiplicateur Lune [0.0 .. 3.0]
    let night_amb_slider = camera.lighting_params.z; // Multiplicateur Nuit / Étoiles [0.0 .. 3.0]

    // Lune : direction tournée par sommet, phase calculée une fois par image
    let moon_dir = normalize(in.moon_dir);
    let moon_phase = camera.moon.w;
    let moon_elevation = dot(n_sphere, moon_dir);
    let moon_above_horizon = clamp((moon_elevation + 0.04) / 0.18, 0.0, 1.0);
    // Intensité effective du clair de lune : présent uniquement de nuit lorsque la Lune est levée
    let moon_intensity = moon_above_horizon * moon_phase * night_factor * moon_slider;

    // Lumière directe lunaire : faisceau directionnel argenté créant du relief et des ombres nocturnes
    let ndotm = dot(n, moon_dir);
    let moon_direct = max(ndotm, 0.0);
    let moon_half_lambert = pow(clamp(ndotm * 0.5 + 0.5, 0.0, 1.0), 1.4);
    let direct_moon_level = 0.16 * mix(moon_half_lambert, moon_direct, 0.45) * moon_intensity;
    let moon_direct_color = vec3<f32>(0.72, 0.85, 1.0) * direct_moon_level;

    // Lumière ambiante :
    // - Jour et crépuscule : irradiance du ciel calculée par l'atmosphère, plus bleue sur le
    //   dessus, plus chaude sur les flancs tournés vers le soleil couchant
    // - Nuit sans lune : obscurité stellaire (modulé par night_amb_slider)
    // - Nuit sous clair de lune : lueur bleutée argentée généreuse (modulée par moon_slider)
    // Le relief voxel masque une bonne part du ciel (marches, falaises voisines) : seule une
    // fraction de l'irradiance d'un plan dégagé atteint les faces
    let sun_ambient = sky_light(in.world_pos, n, l) * 0.6;

    let starlight_ambient = vec3<f32>(0.32, 0.42, 0.70) * (0.038 * night_amb_slider); // Nuit noire sans lune
    let moonlight_ambient = vec3<f32>(0.48, 0.62, 0.94) * (0.075 * moon_intensity); // Surcroît clair de lune
    // Une aurore forte éclaire un peu le sol de vert
    let aurora_light = aurora_ambient(n, n_sphere) * night_amb_slider;
    let night_ambient_total = starlight_ambient + moonlight_ambient + aurora_light;

    let ndotl = dot(n, l);
    let direct = max(ndotl, 0.0);
    let half_lambert = pow(clamp(ndotl * 0.5 + 0.5, 0.0, 1.0), 1.35);
    // Lambert majoritaire : en HDR, le contraste soleil / ombre est porté par le tonemapper
    // L'eau renvoie surtout le ciel (reflets plus bas) : peu de diffus pour garder un bleu profond
    let water_diffuse = select(1.0, 0.45, is_water);
    // Ombres portées : n'atténuent que la lumière directe, le ciel continue d'éclairer
    let sun_vis = select(1.0, sun_visibility(in.world_pos, n_facet, l), day_factor > 0.0);
    let direct_level = mix(half_lambert, direct, 0.65) * water_diffuse * sun_vis;

    // Éclairage combiné : ambiance (ciel / nuit étoilée / clair de lune) + soleil direct + lune directe
    // Éclair : un instant, tout s'éclaire d'une lumière blanc bleuté
    let flash_light = vec3<f32>(1.3, 1.4, 1.7) * camera.weather.w * (0.4 + 0.6 * facing_up);
    // Torches, lampadaires, lave : une lumière chaude qui ne dépend ni du soleil ni des ombres
    // (répandue bloc à bloc au maillage : voxel_mesh.rs, block_light.rs)
    // Les faces d'un bloc qui éclaire (1 tout rond, les autres s'arrêtent à 0,96) brillent en plus
    let torch_light = TORCH_COLOR * (in.block_light * in.block_light * TORCH_INTENSITY);
    let emissive = TORCH_COLOR * select(0.0, EMISSIVE_GLOW, in.block_light > 0.98);
    // Avant l'orage, la lumière du jour tourne au jaune-vert
    let storm_tint = pre_storm_tint();
    let total_light = (night_ambient_total * night_factor + sun_ambient + sun_color * direct_level) * storm_tint + moon_direct_color + flash_light + torch_light + spell_light(in.world_pos, n);

    // 5. Reflets spéculaires d'eau et de glace
    var specular_light = vec3<f32>(0.0);
    let ndoth = max(dot(n, h), 0.0);
    let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);

    if (is_water) {
        // Reflet spéculaire Blinn-Phong pour l'océan
        let spec_power = mix(48.0, 96.0, orbit_factor);
        let sun_spec = pow(ndoth, spec_power) * 1.8 * sun_vis;
        // Effet Fresnel rasante
        let fresnel = pow(1.0 - ndotv, 5.0) * 0.45 + 0.05;
        // Reflet du ciel : sa lumière moyenne (irradiance d'une surface horizontale)
        let sky_reflection = sky_light(in.world_pos, n_sphere, l);

        // Reflet spéculaire lunaire sur l'océan (traînée argentée miroitante sous la Lune la nuit)
        let h_moon = normalize(moon_dir + view_dir);
        let ndoth_moon = max(dot(n, h_moon), 0.0);
        let moon_spec = pow(ndoth_moon, spec_power) * 1.8 * clamp(ndotm * 2.0, 0.0, 1.0) * moon_intensity;
        let moon_spec_color = vec3<f32>(0.75, 0.88, 1.0);
        let night_water_glint = vec3<f32>(0.25, 0.35, 0.60) * (0.04 * night_amb_slider + 0.10 * moon_intensity);
        let night_water_spec = (moon_spec_color * moon_spec + (night_water_glint + aurora_light * 3.0) * fresnel) * night_factor;

        let water_spec = sun_color * sun_spec * clamp(ndotl * 2.0, 0.0, 1.0) + sky_reflection * fresnel + night_water_spec;
        specular_light += water_spec;
    } else if (is_snow) {
        // Scintillement cristallin diffus sur les névés et glaciers (soleil de jour et lune la nuit)
        let snow_glint = pow(ndoth, 24.0) * 0.40 * clamp(ndotl * 2.0, 0.0, 1.0) * sun_vis;
        let snow_moon_glint = pow(max(dot(n, normalize(moon_dir + view_dir)), 0.0), 20.0) * 0.15 * moon_intensity;
        specular_light += sun_color * snow_glint + vec3<f32>(0.92, 0.95, 1.0) * snow_moon_glint;
    }

    // Sol mouillé : il renvoie le ciel (Fresnel, surtout aux angles rasants) et un éclat du soleil,
    // fort dans les flaques
    if (wet > 0.001) {
        let shine = wet * (0.4 + 0.15 * drop_spot + 0.45 * puddle);
        // Ronds des gouttes dans les flaques, tant qu'il pleut, près du joueur
        var n_wet = n_facet;
        var crest = 0.0;
        let rain_now = camera.weather_misc.w;
        if (puddle > 0.01 && rain_now > 0.02 && blocks_away < 60.0) {
            // Mêmes axes fixes que `ground` : les pentes des ronds suivent le sol
            let axes = ground_axes();
            let ta = axes[0];
            let tb = axes[1];
            let r = rain_ripples(ground, camera.weather_misc.z, rain_now);
            let near = (1.0 - smoothstep(30.0, 60.0, blocks_away)) * puddle;
            n_wet = normalize(n_facet + (ta * r.x + tb * r.y) * 0.6 * near);
            crest = r.z * near;
        }
        let ndoth_w = max(dot(n_wet, h), 0.0);
        let ndotv_w = clamp(dot(n_wet, view_dir), 0.0, 1.0);
        // Les flaques sont des miroirs : elles renvoient le ciel même vues d'en haut
        let wet_fresnel = pow(1.0 - ndotv_w, 4.0) * 0.7 + mix(0.06, 0.5, puddle) + 1.2 * crest;
        // Le ciel reflété : sa luminance, à peu près l'éclairement qu'il donne divisé par pi
        let wet_sky = sky_light(in.world_pos, n_sphere, l) * storm_tint * 0.32;
        // Sous un ciel couvert, plus de soleil à refléter
        let wet_sun = pow(ndoth_w, mix(40.0, 160.0, puddle)) * 2.4 * clamp(ndotl * 2.0, 0.0, 1.0) * sun_vis * (1.0 - clamp(camera.weather.x * 2.0, 0.0, 1.0));
        let wet_flash = vec3<f32>(1.3, 1.4, 1.7) * camera.weather.w * wet_fresnel * 0.8;
        // La Lune se reflète dans les flaques
        let wet_moon = pow(max(dot(n_wet, normalize(moon_dir + view_dir)), 0.0), mix(40.0, 200.0, puddle)) * 1.5 * moon_intensity * clamp(ndotm * 2.0, 0.0, 1.0);
        specular_light += vec3<f32>(0.75, 0.88, 1.0) * wet_moon * shine;
        specular_light += (wet_sky * wet_fresnel + sun_color * wet_sun + wet_flash) * shine;
    }

    // Couleur éclairée de base avec Ambient Occlusion (AO) per-vertex interpolé
    var lit_rgb = base_color * (total_light + emissive) + specular_light;

    // Temps figé de la vision : la lumière baisse, et les veines du Néant rampent sur les blocs
    // depuis le héros, parcourues de pulsations
    if camera.frozen.x > 0.0 {
        lit_rgb = mix(lit_rgb, lit_rgb * 0.7, camera.frozen.x) + void_veins(in.world_pos) * camera.frozen.x;
    }

    // 6. Perspective aérienne : l'air entre la caméra et la surface diffuse la lumière du soleil
    // et du ciel (bleu au loin, doré face au soleil couchant) et atténue la surface. Le même
    // calcul donne la couleur du ciel à l'horizon : le relief lointain s'y fond. Dans
    // l'atmosphère, elle est lue dans le volume précalculé pour la caméra.
    let dist = length(in.to_eye);
    // Air vu depuis la caméra : dans son propre repère, sans rotation
    let aerial = aerial_perspective_screen(camera.camera_pos, -view_dir, screen_ndc(in.clip_position.xy), dist, normalize(camera.light_dir), 12);
    lit_rgb = apply_aerial_perspective(lit_rgb, frozen_air(aerial));

    // Brume nocturne : l'air n'est plus éclairé par le soleil, une lueur bleutée argentée
    // (vers la Lune) remplace la diffusion là où l'air atténue la surface
    let haze = 1.0 - dot(aerial.transmittance, vec3<f32>(1.0 / 3.0));
    let moon_scatter = pow(max(dot(view_dir, -moon_dir), 0.0), 3.0) * moon_intensity;
    let base_night_fog = vec3<f32>(0.018, 0.024, 0.045) * night_amb_slider;
    let moonlit_fog = vec3<f32>(0.035, 0.050, 0.085) + vec3<f32>(0.05, 0.07, 0.11) * moon_scatter;
    let night_fog = mix(base_night_fog, moonlit_fog, clamp(moon_intensity, 0.0, 1.0));
    lit_rgb += night_fog * haze * night_factor;
    lit_rgb = night_mist(lit_rgb, dist);

    // Brouillard, sable, blizzard : la vue se ferme à quelques dizaines de blocs
    lit_rgb = weather_veil(lit_rgb, dist);

    return vec4<f32>(quantization_dither(lit_rgb, in.clip_position.xy), 1.0);
}
