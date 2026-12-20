// =========================================================================
// HeroCraft - Sky & Space Atmosphere Shader (WGSL)
// - Ciel étoilé 3D procédural avec scintillement temporel
// - Soleil éclatant avec disque solaire, assombrissement de limbe et couronne
// - Atmosphère physique (atmosphere.wgsl) : même calcul au sol et depuis l'orbite, le bleu du
//   jour, le coucher de soleil et le limbe de la planète en découlent
// =========================================================================

#import herocraft::common::{camera, HDR_SUN_DISK, quantization_dither, weather_veil_sky, pre_storm_tint, aurora_strength}
#import herocraft::atmosphere::{atmosphere, sky_scattering, ray_sphere, view_origin, view_extra, SUN_REFERENCE}

struct SkyVertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vertex_index: u32) -> SkyVertexOutput {
    var out: SkyVertexOutput;
    // Triangle plein écran en coordonnées NDC couvrant tout l'écran
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0)
    );
    let p = pos[vertex_index];
    out.clip_pos = vec4<f32>(p.x, p.y, 1.0, 1.0); // Z = 1.0 (fond infini)
    out.ndc = p;
    return out;
}

// Fonction de hachage 3D pour la répartition spatiale pseudo-aléatoire des étoiles
fn hash33(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += vec3<f32>(dot(q, q.yxz + vec3<f32>(33.33)));
    return fract((q.xxy + q.yxx) * q.zyx);
}

// Bruit de valeur 3D lisse (interpolation trilinéaire adoucie des coins de la cellule)
fn value_noise(p: vec3<f32>) -> f32 {
    let c = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let n000 = hash33(c).x;
    let n100 = hash33(c + vec3<f32>(1.0, 0.0, 0.0)).x;
    let n010 = hash33(c + vec3<f32>(0.0, 1.0, 0.0)).x;
    let n110 = hash33(c + vec3<f32>(1.0, 1.0, 0.0)).x;
    let n001 = hash33(c + vec3<f32>(0.0, 0.0, 1.0)).x;
    let n101 = hash33(c + vec3<f32>(1.0, 0.0, 1.0)).x;
    let n011 = hash33(c + vec3<f32>(0.0, 1.0, 1.0)).x;
    let n111 = hash33(c + vec3<f32>(1.0, 1.0, 1.0)).x;
    let x00 = mix(n000, n100, w.x);
    let x10 = mix(n010, n110, w.x);
    let x01 = mix(n001, n101, w.x);
    let x11 = mix(n011, n111, w.x);
    return mix(mix(x00, x10, w.y), mix(x01, x11, w.y), w.z);
}

// ------------------------------------------------------------------------------------------------
// Ciel de nuit

// Axe autour duquel tournent le Soleil et les étoiles : la normale du plan de la course du
// Soleil (herocraft_world::sky, `sun_plane`). L'étoile polaire s'y tient.
const SKY_TILT: f32 = 0.409;
fn sky_axis() -> vec3<f32> {
    return vec3<f32>(sin(SKY_TILT), -cos(SKY_TILT), 0.0);
}

// Repère du ciel étoilé : deux axes de son équateur, puis l'axe des pôles
fn sky_basis() -> mat3x3<f32> {
    let k = sky_axis();
    let e1 = vec3<f32>(cos(SKY_TILT), sin(SKY_TILT), 0.0);
    let e2 = cross(k, e1);
    return mat3x3<f32>(e1, e2, k);
}

// Direction du monde vers le repère des étoiles, qui tourne avec la nuit (`camera.night_sky.x`)
fn to_celestial(d: vec3<f32>) -> vec3<f32> {
    let b = sky_basis();
    let local = vec3<f32>(dot(d, b[0]), dot(d, b[1]), dot(d, b[2]));
    let a = camera.night_sky.x;
    let c = cos(a);
    let s = sin(a);
    return vec3<f32>(c * local.x + s * local.y, -s * local.x + c * local.y, local.z);
}

// Direction des étoiles depuis des coordonnées célestes (longitude, latitude), en radians
fn celestial_dir(lon: f32, lat: f32) -> vec3<f32> {
    return vec3<f32>(cos(lat) * cos(lon), cos(lat) * sin(lon), sin(lat));
}

// Couleur d'une étoile selon sa température : `t` de 0 (rouge) à 1 (bleue)
fn star_tint(t: f32) -> vec3<f32> {
    // Teintes discrètes mais lisibles : quelques rouges et orangées, des jaune pâle, la plupart
    // blanc-bleuté
    let red = vec3<f32>(1.0, 0.50, 0.32);
    let orange = vec3<f32>(1.0, 0.74, 0.46);
    let yellow = vec3<f32>(1.0, 0.92, 0.74);
    let white = vec3<f32>(0.92, 0.94, 1.0);
    let blue = vec3<f32>(0.62, 0.74, 1.0);
    if (t < 0.08) {
        return mix(red, orange, t / 0.08);
    }
    if (t < 0.22) {
        return mix(orange, yellow, (t - 0.08) / 0.14);
    }
    if (t < 0.45) {
        return mix(yellow, white, (t - 0.22) / 0.23);
    }
    return mix(white, blue, (t - 0.45) / 0.55);
}

// Repère des étoiles vers le monde (l'inverse de `to_celestial`)
fn from_celestial(c: vec3<f32>) -> vec3<f32> {
    let a = camera.night_sky.x;
    let co = cos(a);
    let si = sin(a);
    let local = vec3<f32>(co * c.x - si * c.y, si * c.x + co * c.y, c.z);
    let b = sky_basis();
    return b[0] * local.x + b[1] * local.y + b[2] * local.z;
}

// Une étoile posée sur la grille des pixels de l'écran : sa direction (repère des étoiles) est
// projetée à l'infini, puis calée au centre d'un pixel. Ainsi chaque étoile est faite de pixels
// pleins, sans trous ni bords grignotés. `frag` : le pixel dessiné ; `size` : 0 un pixel, 1 une
// croix de cinq, 2 un carré de trois ; `spikes` : longueur des aigrettes en pixels (0 : aucune).
fn star_pixel(frag: vec2<f32>, center: vec3<f32>, size: i32, spikes: f32) -> f32 {
    let clip = camera.view_proj * vec4<f32>(from_celestial(center), 0.0);
    if (clip.w <= 1e-6) {
        return 0.0;
    }
    let ndc = clip.xy / clip.w;
    let screen = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) / camera.screen.xy;
    let d = abs(frag - (floor(screen) + 0.5));
    var cover = 0.0;
    if (size == 0) {
        cover = step(max(d.x, d.y), 0.25);
    } else if (size == 1) {
        cover = step(d.x + d.y, 1.25);
    } else {
        cover = step(max(d.x, d.y), 1.25);
    }
    if (spikes > 0.0) {
        let arm = step(min(d.x, d.y), 0.25) * (1.0 - smoothstep(0.0, spikes, max(d.x, d.y)));
        cover = max(cover, arm * 0.55);
    }
    return cover;
}

// Plan de la Voie lactée (dans le repère des étoiles) et son cœur
fn milky_way_normal() -> vec3<f32> {
    return normalize(vec3<f32>(0.35, -0.62, 0.70));
}
fn milky_way_core() -> vec3<f32> {
    let n = milky_way_normal();
    return normalize(cross(n, vec3<f32>(0.0, 0.0, 1.0)));
}

// Densité de la Voie lactée vers `c` : une bande laiteuse, des nuages d'étoiles et des veines de
// poussière sombre, un cœur plus clair. Sert aussi à serrer les étoiles fines dans la bande.
fn milky_way_density(c: vec3<f32>) -> f32 {
    let off = dot(c, milky_way_normal());
    let core = pow(max(dot(c, milky_way_core()), 0.0), 3.0);
    let width = 0.16 + 0.10 * core;
    let band = exp(-(off / width) * (off / width));
    let clouds = value_noise(c * 7.0) * 0.6 + value_noise(c * 17.0) * 0.4;
    // Veines sombres le long du milieu de la bande
    let lane = 1.0 - 0.75 * exp(-pow((off + 0.03 * (value_noise(c * 9.0) - 0.5)) / 0.035, 2.0)) * smoothstep(0.35, 0.7, value_noise(c * 5.0 + vec3<f32>(4.0)));
    return band * (0.45 + 0.9 * clouds) * lane * (1.0 + 2.2 * core);
}

// Constellations propres au monde : des figures fixes pour s'orienter (longitude, latitude en
// degrés). L'étoile polaire se tient sur l'axe du ciel.
const CONSTELLATION_STARS: u32 = 23u;
fn constellation_star(i: u32) -> vec3<f32> {
    // x, y : position (degrés), z : éclat (0 à 1)
    var stars = array<vec3<f32>, 23>(
        // L'étoile polaire
        vec3<f32>(0.0, 90.0, 1.0),
        // La Couronne : un arc de six étoiles près du pôle
        vec3<f32>(20.0, 62.0, 0.7), vec3<f32>(32.0, 58.0, 0.8), vec3<f32>(46.0, 57.0, 1.0),
        vec3<f32>(60.0, 58.5, 0.8), vec3<f32>(72.0, 62.5, 0.65), vec3<f32>(80.0, 68.0, 0.55),
        // Le Chasseur : épaules, ceinture de trois étoiles, pieds
        vec3<f32>(150.0, 12.0, 1.0), vec3<f32>(164.0, 11.0, 0.75), vec3<f32>(155.0, 1.0, 0.7),
        vec3<f32>(157.5, 0.0, 0.75), vec3<f32>(160.0, -1.0, 0.7), vec3<f32>(151.0, -11.0, 0.8),
        vec3<f32>(165.0, -12.0, 1.0),
        // La Flèche : vers l'ouest
        vec3<f32>(250.0, 25.0, 0.9), vec3<f32>(258.0, 27.0, 0.6), vec3<f32>(266.0, 29.0, 0.6),
        vec3<f32>(274.0, 31.0, 0.7), vec3<f32>(270.0, 35.0, 0.55), vec3<f32>(270.0, 27.0, 0.55),
        // Le Losange, au sud
        vec3<f32>(310.0, -48.0, 0.9), vec3<f32>(318.0, -42.0, 0.7), vec3<f32>(326.0, -48.0, 0.8),
    );
    return stars[i];
}

// Planètes : trois points brillants qui ne scintillent pas et se déplacent d'une nuit à l'autre
// le long de l'équateur du ciel (le chemin du Soleil). `days` : jours depuis le début.
fn planet_dir(i: u32, days: f32) -> vec3<f32> {
    // Le Soleil dans le repère des étoiles recule d'un tour par an
    let sun_lon = -camera.night_sky.y * 6.2831853 + 0.0;
    var lon = 0.0;
    var lat = 0.0;
    if (i == 0u) {
        // Planète intérieure, l'étoile du berger : jamais loin du Soleil, le soir ou le matin
        lon = sun_lon + 3.14159 + 0.75 * sin(days * 0.21);
        lat = 0.05 * sin(days * 0.13);
    } else if (i == 1u) {
        lon = 1.3 + days * 0.045;
        lat = 0.03;
    } else {
        lon = 4.1 + days * 0.012;
        lat = -0.04;
    }
    return celestial_dir(lon, lat);
}

// Étoiles, Voie lactée, constellations et planètes vers `c` (repère des étoiles). `px` : angle d'un
// pixel, `low` : 1 près de l'horizon (scintillement plus fort), `t` : temps réel en secondes.
fn render_starfield(c: vec3<f32>, frag: vec2<f32>, low: f32, t: f32, dim: f32) -> vec3<f32> {
    var stars = vec3<f32>(0.0);
    let mw = milky_way_density(c);

    // Deux couches d'un pixel : les moyennes, puis le voile serré des faibles, plus dense dans la
    // Voie lactée. Un point d'un pixel tient dans sa case : une seule case à lire.
    for (var layer = 0; layer < 2; layer = layer + 1) {
        let scale = select(420.0, 190.0, layer == 0);
        let p = c * scale;
        let cell = floor(p);
        let h = hash33(cell + vec3<f32>(f32(layer) * 101.0 + 7.0));
        var chance = select(0.016 + 0.06 * min(mw, 1.0), 0.03, layer == 0);
        // Ciel pâli par les lumières : les faibles disparaissent
        chance *= 1.0 - dim * select(1.0, 0.9, layer == 0);
        if (h.x > chance) {
            continue;
        }
        let center = normalize((cell + vec3<f32>(0.2) + h.yzx * 0.6) / scale);
        let mag = pow(h.y, 2.0);
        let bright = select(0.035 + 0.09 * mag, 0.12 + 0.35 * mag, layer == 0);
        let cover = star_pixel(frag, center, 0, 0.0);
        if (cover <= 0.0) {
            continue;
        }
        let twinkle = 1.0 - (0.2 + 0.45 * low) * (0.5 + 0.5 * sin(t * (3.0 + 6.0 * h.z) + h.x * 300.0));
        stars += star_tint(h.z) * bright * cover * twinkle;
    }
    // Les brillantes, rares : plus grosses, certaines avec des aigrettes qui débordent de leur
    // case, d'où la lecture des cases voisines
    let scale_b = 70.0;
    let base_b = floor(c * scale_b);
    for (var i = 0; i < 27; i = i + 1) {
        let cell = base_b + vec3<f32>(f32(i % 3) - 1.0, f32((i / 3) % 3) - 1.0, f32(i / 9) - 1.0);
        let h = hash33(cell + vec3<f32>(311.0));
        if (h.x > 0.022 * (1.0 - 0.85 * dim)) {
            continue;
        }
        let center = normalize((cell + vec3<f32>(0.2) + h.yzx * 0.6) / scale_b);
        if (dot(c, center) < 0.9995) {
            continue;
        }
        let mag = pow(h.y, 2.0);
        // Aigrettes : seulement les toutes plus brillantes
        let spikes = select(0.0, 2.0 + 3.0 * mag, mag > 0.96);
        let cover = star_pixel(frag, center, select(0, 1, mag > 0.35), spikes);
        let twinkle = 1.0 - (0.2 + 0.45 * low) * (0.5 + 0.5 * sin(t * (2.5 + 5.0 * h.z) + h.x * 900.0));
        stars += star_tint(h.z) * (0.6 + 2.0 * mag) * cover * twinkle;
    }

    // Constellations et étoile polaire
    for (var i = 0u; i < CONSTELLATION_STARS; i = i + 1u) {
        let s = constellation_star(i);
        // Ébloui : seules les plus brillantes restent
        if (s.z < 0.85 && dim > 0.5) {
            continue;
        }
        let dir = celestial_dir(radians(s.x), radians(s.y));
        if (dot(c, dir) < 0.9995) {
            continue;
        }
        let cover = star_pixel(frag, dir, select(0, 1, s.z > 0.75), select(0.0, 5.0 * s.z, s.z > 0.95 || i == 0u));
        let twinkle = 1.0 - (0.15 + 0.35 * low) * (0.5 + 0.5 * sin(t * 4.0 + f32(i) * 1.7));
        let tint = select(vec3<f32>(1.0, 0.97, 0.92), vec3<f32>(0.82, 0.9, 1.0), i == 0u || (i >= 7u && i <= 13u));
        stars += tint * (1.2 + 3.0 * s.z) * cover * twinkle * (1.0 - 0.6 * dim);
    }

    // Planètes : un disque net de deux pixels, une lumière fixe
    let days = camera.time / 1200.0;
    for (var i = 0u; i < 3u; i = i + 1u) {
        let dir = planet_dir(i, days);
        if (dot(c, dir) < 0.9995) {
            continue;
        }
        let cover = star_pixel(frag, dir, select(1, 2, i == 0u), 0.0);
        let tint = select(select(vec3<f32>(1.0, 0.93, 0.78), vec3<f32>(1.0, 0.58, 0.40), i == 1u), vec3<f32>(1.0, 0.98, 0.9), i == 0u);
        stars += tint * select(4.0, 9.0, i == 0u) * cover;
    }

    // La Voie lactée : un voile laiteux, bleuté dans les bras et doré vers le cœur
    let core = pow(max(dot(c, milky_way_core()), 0.0), 4.0);
    let mw_tint = mix(vec3<f32>(0.70, 0.78, 1.0), vec3<f32>(1.0, 0.88, 0.70), core);
    // Ébloui : seules quelques étoiles brillantes restent, plus pâles, et la Voie lactée disparaît
    stars *= 1.0 - 0.5 * dim;
    stars += mw_tint * mw * 0.030 * (1.0 - dim);
    return stars;
}

// Étoiles filantes : de temps en temps une trace brève, souvent les nuits de pluie d'étoiles
// filantes, qui partent toutes alors d'un même point du ciel. `up` : le zénith, `t` : temps réel.
fn meteors(ray: vec3<f32>, up: vec3<f32>, px: f32, t: f32) -> vec3<f32> {
    let shower = camera.night_sky.z;
    // Le radiant de la pluie, fixé dans le ciel étoilé, ramené dans le monde
    let b = sky_basis();
    let a = camera.night_sky.x;
    let rl = celestial_dir(2.4, 0.7);
    let rw = vec3<f32>(cos(a) * rl.x - sin(a) * rl.y, sin(a) * rl.x + cos(a) * rl.y, rl.z);
    let radiant = b[0] * rw.x + b[1] * rw.y + b[2] * rw.z;
    var east = cross(up, vec3<f32>(0.0, 1.0, 0.0));
    east = select(normalize(east), vec3<f32>(1.0, 0.0, 0.0), length(east) < 1e-3);
    let north = cross(east, up);
    var col = vec3<f32>(0.0);
    let slot_len = 0.8;
    let candidates = 1 + i32(shower * 5.0);
    for (var k = 0; k < candidates; k = k + 1) {
        // Chaque tranche de temps peut avoir sa trace ; elles se chevauchent d'une tranche à l'autre
        for (var back = 0; back < 2; back = back + 1) {
            let slot = floor(t / slot_len) - f32(back) + f32(k) * 1000.0;
            let h = hash33(vec3<f32>(slot, f32(k) * 7.0, 3.0));
            let chance = select(0.05, 0.05 + 0.55 * shower, k > 0) + select(0.0, 0.15 * shower, k == 0);
            if (h.x > chance) {
                continue;
            }
            let h2 = hash33(vec3<f32>(slot, f32(k) * 7.0, 11.0));
            let life = 0.35 + 0.5 * h2.x;
            let age = (t - (floor(t / slot_len) - f32(back)) * slot_len - h.y * slot_len * 0.5) / life;
            if (age < 0.0 || age > 1.0) {
                continue;
            }
            // Départ entre 25° et 75° au-dessus de l'horizon
            let az = h.z * 6.2831853;
            let el = radians(25.0 + 50.0 * h2.y);
            let start = normalize(up * sin(el) + (east * cos(az) + north * sin(az)) * cos(el));
            // Direction : en s'éloignant du radiant pendant une pluie, sinon au hasard, vers le bas
            var dir = normalize(start - radiant * dot(start, radiant));
            let random_dir = normalize(cross(start, up) * (h2.z - 0.5) * 2.0 - up * 0.6);
            let along_r = normalize(random_dir - start * dot(random_dir, start));
            dir = select(along_r, normalize(dir - start * dot(dir, start)), shower > 0.3 && h2.z > 0.25);
            let normal = normalize(cross(start, dir));
            // Position sur l'arc, et distance à l'arc
            let s_ray = atan2(dot(ray, dir), dot(ray, start));
            let perp = abs(dot(ray, normal)) / px;
            let arc_len = radians(8.0 + 14.0 * h2.y);
            let head = age * arc_len;
            let tail = arc_len * 0.35;
            let behind = head - s_ray;
            if (perp > 1.0 || behind < 0.0 || behind > tail || dot(ray, start) < 0.0) {
                continue;
            }
            let fade = (1.0 - behind / tail) * sin(age * 3.14159);
            let head_glow = 1.0 - smoothstep(0.0, 3.0 * px, behind);
            let tint = mix(vec3<f32>(1.0, 0.95, 0.85), vec3<f32>(0.75, 1.0, 0.85), h2.x);
            col += tint * (fade * (1.0 - perp) * 2.5 + head_glow * 3.0);
        }
    }
    return col;
}

// Un ruban d'aurore vu de dessous : sa trace au sol (repère vers le pôle `x`, de côté `y`) est une
// courbe en S qui ondule lentement. Rend l'écart à la courbe et la position le long du ruban.
fn aurora_ribbon(p: vec2<f32>, k: f32, t: f32) -> vec2<f32> {
    // Loin du joueur, vers le pôle : vus de profil, le pied à 15-28° au-dessus de l'horizon
    let base = select(select(3.6, 2.6, k > 0.5), 1.9, k > 1.5);
    let y = p.y + k * 3.7;
    let x = base + 0.6 * sin(y * 0.42 + k * 2.1 + t * 0.05) + 0.22 * sin(y * 1.1 - t * 0.09 + k) + 0.35 * (value_noise(vec3<f32>(y * 0.25, t * 0.03, k * 5.0)) - 0.5);
    return vec2<f32>(p.x - x, y);
}

// Aurores près des pôles : plusieurs grands rideaux qui montent haut, rayés de plis verticaux,
// le pied net et vif (blanc-vert), le haut qui s'efface en violet puis en rose. Les plis glissent
// le long des rideaux et l'éclat pulse. `up` : le zénith du joueur, `t` : temps réel, `pixel` :
// pour le tramage de la marche.
fn aurora(ray: vec3<f32>, up: vec3<f32>, t: f32, pixel: vec2<f32>) -> vec3<f32> {
    let lat = up.y;
    let activity = aurora_strength();
    let elev = dot(ray, up);
    if (activity < 0.02 || elev < 0.0) {
        return vec3<f32>(0.0);
    }
    // Repère du sol : vers le pôle magnétique (l'axe y), et de côté
    var pole = vec3<f32>(0.0, select(-1.0, 1.0, lat >= 0.0), 0.0);
    pole = pole - up * dot(pole, up);
    pole = select(normalize(pole), vec3<f32>(1.0, 0.0, 0.0), length(pole) < 1e-3);
    let side = cross(up, pole);
    let flat_dir = vec2<f32>(dot(ray, pole), dot(ray, side));
    let jitter = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
    var col = vec3<f32>(0.0);
    var glow = vec3<f32>(0.0);
    let steps = 64;
    let height = 2.0;
    for (var i = 0; i < steps; i = i + 1) {
        // Hauteur dans le voile : de son pied (0) à son sommet (1)
        let z = (f32(i) + jitter) / f32(steps);
        let h = 1.0 + z * height;
        let p = flat_dir * (h / max(elev, 0.02));
        for (var k = 0; k < 3; k = k + 1) {
            let r = aurora_ribbon(p, f32(k), t);
            let foot = smoothstep(0.0, 0.01, z);
            // Couleur : turquoise menthe au pied, bleu-vert, violet, puis le bout rose-mauve
            var tint = mix(vec3<f32>(0.45, 1.0, 0.82), vec3<f32>(0.12, 0.9, 0.72), smoothstep(0.0, 0.25, z));
            tint = mix(tint, vec3<f32>(0.65, 0.30, 1.0), smoothstep(0.10, 0.42, z));
            tint = mix(tint, vec3<f32>(0.95, 0.40, 0.92), smoothstep(0.5, 0.95, z));
            // Lueur douce autour : le ciel voisin s'éclaire, teinté de violet
            let near = exp(-(r.x / 0.45) * (r.x / 0.45)) * foot * (1.0 - z);
            glow += mix(vec3<f32>(0.08, 0.30, 0.26), vec3<f32>(0.32, 0.14, 0.55), smoothstep(0.0, 0.5, z)) * near;
            // Le voile est mince : il brille surtout là où on le voit par la tranche (ses plis),
            // la lumière s'y accumule le long du regard
            let width = 0.025;
            let sheet_core = exp(-(r.x / width) * (r.x / width));
            // Vu de face, le rideau garde son éclat : des rayons verticaux serrés sur un voile plus
            // large, qui font les draperies
            let face = exp(-(r.x / 0.14) * (r.x / 0.14));
            let rays = pow(value_noise(vec3<f32>(r.y * 14.0 + t * 0.15, f32(k) * 3.0, 6.0)), 3.0);
            let sheet = sheet_core + face * (0.03 + 0.75 * rays);
            if (sheet < 0.01) {
                continue;
            }
            // Éclat qui varie lentement le long du ruban, et des stries fines et douces
            let opacity = 0.35 + 0.65 * value_noise(vec3<f32>(r.y * 0.9 - t * 0.08, f32(k) * 3.0, 1.0));
            let fine = value_noise(vec3<f32>(r.y * 24.0 + t * 0.2, f32(k) * 3.0, 4.0));
            let reach = 0.6 + 0.4 * value_noise(vec3<f32>(r.y * 4.0 - t * 0.2, f32(k) * 3.0, 2.0));
            let fall = exp(-z * 1.1 / reach) * (1.0 - smoothstep(0.65, 1.0, z / reach));
            let far = select(select(0.6, 0.8, k == 1), 1.0, k == 2);
            let pulse = 0.8 + 0.2 * sin(t * 0.6 + f32(k) * 2.0 + r.y * 0.4);
            col += tint * sheet * opacity * (0.85 + 0.3 * fine) * foot * fall * far * pulse;
        }
    }
    let fade = activity * smoothstep(0.0, 0.08, elev) / f32(steps);
    return (col * 3.0 + glow * 0.025) * fade;
}

// Structure représentant la position et la phase de la Lune

// Calcule la position orbitale et la phase de la Lune en temps réel
// - Période orbitale : 21 minutes (1260 secondes)
// - Inclinaison orbitale lunaire : ~28.5° (0.497 rad)
// - Cycle synodique complet (retour à la même phase) : 21 jours de jeu (420 minutes)
// - Déphasage initial (+3.69 rad) pour garantir une pleine lune majestueuse dès la première nuit

// Couleur d'une bande d'arc-en-ciel, `t` de 0 (violet, dedans) à 1 (rouge, dehors) ; noire hors
// de la bande
fn rainbow_band(t: f32) -> vec3<f32> {
    if (t < 0.0 || t > 1.0) {
        return vec3<f32>(0.0);
    }
    let edge = smoothstep(0.0, 0.18, t) * (1.0 - smoothstep(0.82, 1.0, t));
    let hue = (1.0 - t) * 0.78;
    let c = clamp(abs(fract(vec3<f32>(hue) + vec3<f32>(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3<f32>(0.0), vec3<f32>(1.0));
    return c * c * edge;
}

// Clarté du soleil au sol, approchée : elle baisse quand il descend
fn sun_color_at_ground(up: vec3<f32>, l: vec3<f32>) -> vec3<f32> {
    let h = dot(up, l);
    return vec3<f32>(1.0, 0.92, 0.80) * smoothstep(-0.02, 0.15, h);
}

// Rayon vers le pixel `ndc`, sans passer par la position de la caméra : une direction `d` (w = 0)
// se projette en `A d`, où A ne contient que la rotation de la vue et la perspective. Le pixel
// fixe deux plans, (ligne x - ndc.x ligne w) · d = 0 et (ligne y - ndc.y ligne w) · d = 0 : `d` est
// leur intersection, du côté où w est positif (devant la caméra).
fn sky_ray(ndc: vec2<f32>) -> vec3<f32> {
    let m = camera.view_proj;
    let rx = vec3<f32>(m[0].x, m[1].x, m[2].x);
    let ry = vec3<f32>(m[0].y, m[1].y, m[2].y);
    let rw = vec3<f32>(m[0].w, m[1].w, m[2].w);
    let d = normalize(cross(rx - ndc.x * rw, ry - ndc.y * rw));
    return select(-d, d, dot(rw, d) > 0.0);
}

@fragment
fn fs_sky(in: SkyVertexOutput) -> @location(0) vec4<f32> {
    // Direction du rayon tirée de la seule rotation de la vue : la matrice inverse, qui porte la
    // position de la caméra (des centaines de milliers d'unités), perdait des chiffres et faisait
    // trembler les étoiles quand on bougeait.
    let ray_dir = sky_ray(in.ndc);

    let l = normalize(camera.light_dir);
    let cos_sun = dot(ray_dir, l);

    // Multiplicateurs d'intensité interactifs pilotés par les sliders de l'interface
    let moon_slider = camera.lighting_params.x;      // Multiplicateur Lune [0.0 .. 3.0]
    let night_amb_slider = camera.lighting_params.z; // Multiplicateur Nuit / Étoiles [0.0 .. 3.0]

    // Lune orbitale : direction et phase calculées une fois par image (renderer.rs)
    let moon_dir = camera.moon.xyz;
    let moon_phase = camera.moon.w;
    let cos_moon = dot(ray_dir, moon_dir);
    let moon_radius_cos = 0.99848; // rayon apparent ~3,2°
    // Bord du disque lissé sur un pixel : la distance (corde) au centre de la Lune est comparée à
    // son rayon, à l'échelle de l'écart d'un pixel au suivant. Sans cela, le disque tranché net
    // (le ciel n'a pas de MSAA) montrait ses marches d'escalier, surtout bas sur l'horizon où il
    // tranche sur le ciel rougi.
    let moon_radius = sqrt(2.0 * (1.0 - moon_radius_cos));
    let moon_dist = length(ray_dir - moon_dir);
    let pixel_angle = max(fwidth(moon_dist), 1e-6);
    let moon_cover = clamp((moon_radius - moon_dist) / pixel_angle + 0.5, 0.0, 1.0);
    let is_moon_disk = moon_cover > 0.0;

    // 1. Soleil (disque avec assombrissement du limbe et couronne). Le halo large autour du
    // disque vient de la diffusion de Mie de l'atmosphère.
    var sun_color = vec3<f32>(0.0);
    let sun_radius_cos = 0.9992; // ~2.3° de diamètre apparent
    if (cos_sun > sun_radius_cos && moon_cover < 1.0) {
        // Disque solaire avec assombrissement de limbe (occultable lors d'une éclipse par la Lune)
        let limb = clamp((cos_sun - sun_radius_cos) / (1.0 - sun_radius_cos), 0.0, 1.0);
        let sun_core = mix(vec3<f32>(1.0, 0.85, 0.5), vec3<f32>(1.0, 1.0, 0.95), pow(limb, 0.5));
        sun_color += sun_core * 4.5 * (1.0 - moon_cover);
    }
    let corona = pow(clamp(cos_sun, 0.0, 1.0), 128.0) * 1.8;
    // Éclairement hors atmosphère : le disque est blanc à midi et rougit avec la transmittance
    sun_color = (sun_color + vec3<f32>(1.0, 0.82, 0.55) * corona) * (atmosphere.sun_illuminance / SUN_REFERENCE) * HDR_SUN_DISK;

    // 2. Lune (Disque sphérique 3D, phases lumineuses, cratères, mers et lumière cendrée)
    var moon_disk_color = vec3<f32>(0.0);
    if (is_moon_disk) {
        let rho = clamp(moon_dist / moon_radius, 0.0, 1.0);
        let z_local = sqrt(max(1.0 - rho * rho, 0.0));
        let v_tangent = ray_dir - moon_dir * cos_moon;
        let len_tangent = length(v_tangent);
        let d_tangent = select(vec3<f32>(0.0), v_tangent / max(len_tangent, 1e-6), len_tangent > 1e-6);

        // Normale sphérique extérieure de la surface de la Lune
        let n_moon = normalize(d_tangent * rho - moon_dir * z_local);

        // Éclairage direct par le Soleil sur la surface de la Lune
        let sun_incidence = dot(n_moon, l);
        let smooth_terminator = smoothstep(-0.04, 0.08, sun_incidence);
        let direct_lunar_light = smooth_terminator * pow(clamp(sun_incidence + 0.08, 0.0, 1.0), 0.6);

        // Lumière cendrée (Earthshine) éclairant la face non-ensoleillée de la Lune
        let earthshine = 0.040 * (1.0 - moon_phase) * (1.0 - smooth_terminator);
        let lunar_illumination = direct_lunar_light + earthshine;

        // Texture procédurale : Mers lunaires (Maria) et cratères. Les cratères sont des taches
        // de bruit lisse : l'ancien hachage `fract(sin(...) * 43758)` changeait à chaque pixel et
        // couvrait le disque d'un grain de pixels isolés.
        let maria = smoothstep(0.30, 0.65, sin(n_moon.x * 2.8 + 0.4) * cos(n_moon.y * 3.2 + 0.3) + sin(n_moon.z * 3.0) * 0.25);
        let maria_albedo = mix(0.62, 0.98, maria);
        let crater_noise = value_noise(n_moon * 7.0 + vec3<f32>(3.1, 7.7, 1.3)) * 0.65 + value_noise(n_moon * 17.0) * 0.35;
        let crater_albedo = smoothstep(0.58, 0.78, crater_noise) * 0.12;
        let moon_albedo = (maria_albedo * mix(1.0, 0.72, maria) - crater_albedo * 1.8 + 0.12) * vec3<f32>(0.90, 0.95, 1.0);

        let limb_darkening = pow(z_local, 0.25);
        moon_disk_color = moon_albedo * lunar_illumination * (0.85 + 0.15 * limb_darkening) * 6.5;
    }

    // Halo / aura argentée autour de la Lune
    let moon_corona = pow(clamp(cos_moon, 0.0, 1.0), 128.0) * 0.45 * moon_phase;
    let moon_wide_glow = pow(clamp(cos_moon, 0.0, 1.0), 24.0) * 0.09 * moon_phase;
    // Halo net : une lueur serrée qui borde le disque et retombe vite
    let moon_edge = max(moon_dist - moon_radius, 0.0) / moon_radius;
    let moon_rim = exp(-moon_edge * 3.5) * 0.35 * moon_phase * select(1.0, 0.0, is_moon_disk && moon_cover >= 1.0);
    let moon_aura = vec3<f32>(0.54, 0.78, 1.0) * (moon_corona + moon_wide_glow + moon_rim);
    // Anneaux de la Lune : un disque mince autour d'elle, incliné d'une vingtaine de degrés sur la
    // ligne de visée, fixé dans le ciel (son axe ne dépend que de la direction de la Lune)
    var ring = 0.0;
    {
        var north = vec3<f32>(0.0, 1.0, 0.0) - moon_dir * moon_dir.y;
        north = select(normalize(north), vec3<f32>(1.0, 0.0, 0.0), length(north) < 1e-3);
        let axis = normalize(moon_dir * 0.34 + north * 0.94);
        let denom = dot(ray_dir, axis);
        if (abs(denom) > 1e-4) {
            let t_ring = dot(moon_dir, axis) / denom;
            let p_ring = ray_dir * t_ring - moon_dir;
            let r_ring = length(p_ring) / moon_radius;
            let band = smoothstep(1.45, 1.55, r_ring) * (1.0 - smoothstep(1.95, 2.05, r_ring));
            let gap = 1.0 - 0.7 * smoothstep(1.68, 1.72, r_ring) * (1.0 - smoothstep(1.76, 1.80, r_ring));
            // Derrière le disque, l'anneau est caché
            let hidden = select(0.0, moon_cover, t_ring > 1.0);
            ring = band * gap * (1.0 - hidden) * t_ring * step(0.0, t_ring);
        }
    }
    let moon_ring = vec3<f32>(0.83, 0.91, 1.0) * ring * 0.45 * moon_phase;
    let moon_color = (moon_disk_color * moon_cover + moon_aura + moon_ring) * moon_slider;

    // 3. Atmosphère : lumière diffusée le long du rayon et transmittance vers l'espace (vue du
    // ciel précalculée pour la caméra dans l'atmosphère, marche depuis l'orbite)
    let scattering = sky_scattering(camera.camera_pos, ray_dir, l, 32);
    // Ce qui est derrière l'atmosphère (soleil, Lune, étoiles) est caché par la planète dessinée
    let hits_planet = ray_sphere(view_origin(camera.camera_pos), ray_dir, atmosphere.bottom_radius + view_extra()).x > 0.0;
    let behind = select(scattering.transmittance, vec3<f32>(0.0), hits_planet);

    // 4. Étoiles : noyées par un ciel lumineux, comme l'œil qui ne les distingue plus de jour
    let sky_luma = dot(scattering.inscatter, vec3<f32>(0.2126, 0.7152, 0.0722));
    let up_n = normalize(camera.camera_pos);
    let elev = dot(ray_dir, up_n);
    let low = 1.0 - smoothstep(0.0, 0.5, elev);
    let real_t = camera.weather_misc.z;
    let star_px = max(length(fwidth(ray_dir)), 1e-5);
    let dim = camera.night_extra.y;
    let dark = exp(-sky_luma * 12.0);
    // Sous une aurore, le ciel s'éclaire : les étoiles faiblissent un peu
    let aurora_dim = 1.0 - 0.35 * aurora_strength();
    // Près de l'horizon, l'air épais les éteint et les rougit ; l'ensemble un peu plus doux
    let extinction = mix(vec3<f32>(0.30, 0.20, 0.13), vec3<f32>(1.0), smoothstep(0.0, 0.4, elev)) * 0.7;
    var night_lights = render_starfield(to_celestial(ray_dir), in.clip_pos.xy, low, real_t, dim) * extinction * night_amb_slider * dark * aurora_dim;
    // Étoiles filantes et aurores, vues du sol, la nuit
    let ground_view = camera.lighting_params_ext.w;
    night_lights += meteors(ray_dir, up_n, star_px, real_t) * dark * ground_view * (1.0 - 0.6 * dim);
    night_lights += aurora(ray_dir, up_n, real_t, in.clip_pos.xy) * dark * ground_view * night_amb_slider;
    // De jour, vu du sol, plus rien : le ciel bleu sombre du zénith ne suffisait pas à les noyer.
    // Elles pâlissent quand le Soleil approche de l'horizon et ont disparu quand il est levé.
    let sun_up = dot(l, up_n);
    let night_only = mix(1.0, 1.0 - smoothstep(-0.12, 0.02, sun_up), ground_view);
    let visible_stars = night_lights * (1.0 - moon_cover) * night_only;

    // 5. Lueur nocturne de l'air (bleu nuit), proportionnelle à l'épaisseur d'air traversée
    let air_path = clamp((1.0 - scattering.transmittance.b) * 2.5, 0.0, 1.0);
    let night_glow = vec3<f32>(0.006, 0.009, 0.028) * night_amb_slider * air_path;

    // 6. Ciel voilé (météo, vue du sol seulement) : le bleu tourne au gris, le soleil, la Lune et
    // les étoiles disparaissent derrière les nuages ; l'éclair illumine tout le ciel
    let overcast = camera.weather.x * camera.lighting_params_ext.w;
    let grey = dot(scattering.inscatter, vec3<f32>(0.42, 0.40, 0.18));
    let grey_sky = vec3<f32>(grey) * vec3<f32>(0.90, 0.93, 1.0);
    let inscatter = mix(scattering.inscatter, grey_sky, overcast * 0.85);
    let veil = 1.0 - 0.97 * smoothstep(0.15, 0.7, overcast);
    let flash = vec3<f32>(0.9, 0.95, 1.2) * camera.weather.w * camera.lighting_params_ext.w;
    // Halo de 22° autour de la Lune quand un voile léger de nuages la couvre
    let halo_angle = degrees(acos(clamp(cos_moon, -1.0, 1.0)));
    let thin_veil = smoothstep(0.08, 0.25, overcast) * (1.0 - smoothstep(0.45, 0.7, overcast));
    let halo_ring = exp(-pow((halo_angle - 22.0) / 1.2, 2.0));
    let halo = mix(vec3<f32>(1.0, 0.85, 0.75), vec3<f32>(0.80, 0.88, 1.0), smoothstep(21.0, 23.5, halo_angle)) * halo_ring * thin_veil * moon_phase * 0.05 * moon_slider * dark;
    // Ébloui par une lumière proche : l'œil ne s'habitue plus au noir, le ciel paraît un peu
    // moins noir
    let light_haze = vec3<f32>(0.020, 0.024, 0.034) * dim * dark;
    // La nuit, l'œil voit en bleu (effet Purkinje) : la Lune paraît blanche, à peine jaunie par
    // l'air épais
    let moon_through = pow(max(behind, vec3<f32>(0.0)), vec3<f32>(0.35));
    var sky = inscatter * pre_storm_tint() + night_glow + (sun_color * behind + moon_color * moon_through + visible_stars * behind) * veil + flash + halo + light_haze;

    // 7. Arc-en-ciel, dos au soleil, après l'averse : l'arc principal à 42° du point opposé au
    // soleil (rouge dehors, violet dedans), un second plus pâle à 51°, couleurs inversées, et le
    // ciel un peu plus clair dans l'arc
    let rainbow = camera.weather_misc.x * camera.lighting_params_ext.w;
    let up = normalize(camera.camera_pos);
    let sun_height = dot(up, l);
    if (rainbow > 0.001 && sun_height > -0.02 && sun_height < 0.72) {
        let angle = degrees(acos(clamp(dot(ray_dir, -l), -1.0, 1.0)));
        let above = smoothstep(-0.02, 0.06, dot(ray_dir, up));
        let primary = rainbow_band((angle - 40.3) / 2.6);
        let secondary = rainbow_band(1.0 - (angle - 50.2) / 3.4) * 0.35;
        let inside = (1.0 - smoothstep(37.0, 40.5, angle)) * 0.06;
        let sun_level = dot(sun_color_at_ground(up, l), vec3<f32>(0.3, 0.5, 0.2));
        let strength = rainbow * above * smoothstep(-0.02, 0.08, sun_height) * (1.0 - smoothstep(0.55, 0.72, sun_height));
        sky += (primary + secondary + vec3<f32>(inside)) * strength * sun_level * 0.9 * (0.4 + dot(inscatter, vec3<f32>(0.33)));
    }
    // Brouillard, sable, blizzard : le ciel disparaît dans le voile
    sky = weather_veil_sky(sky, dot(ray_dir, up) * camera.lighting_params_ext.w);
    // Temps figé de la vision : la nuit tombe, le ciel vire au violet du Néant
    let frozen_sky = mix(sky, vec3<f32>(0.262, 0.0, 1.0) * 0.02 + sky * 0.08, camera.frozen.x);
    return vec4<f32>(quantization_dither(frozen_sky, in.clip_pos.xy), 1.0);
}
