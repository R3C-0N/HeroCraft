// =========================================================================
// HeroCraft - Module WGSL partagé (naga_oil)
// Uniforme caméra commun au ciel, au terrain et aux nuages. La Lune y est calculée une fois par
// image (renderer.rs, `compute_moon_data`) : sa position reste la même partout.
// =========================================================================
#define_import_path herocraft::common

struct CameraUniform {
    view_proj: mat4x4<f32>,
    // Inverse de la vue l'œil à l'origine : direction d'un point de l'écran (`view_ray`), ou
    // position relative à camera_pos
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec3<f32>,
    planet_radius: f32,
    light_dir: vec3<f32>,
    time: f32,
    lighting_params: vec4<f32>,
    lighting_params_ext: vec4<f32>,
    cloud_params: vec4<f32>,
    // x : surcroît de rayon du globe apparent, (k - 1) × rayon de la mer (0 = vraie courbure), y : k,
    // z et w : distances au sol depuis la caméra où l'aplatissement commence et devient complet
    flatten: vec4<f32>,
    // Direction de la Lune (xyz) et sa phase éclairée (w, 0 à 1)
    moon: vec4<f32>,
    // x, y : inverse de la taille de l'image en pixels ; z : amplitude relative du tramage avant
    // l'écriture dans une cible HDR à mantisse courte (0 en Rgba16Float) ; w : part de vue
    // orbitale (0 au sol, 1 en orbite haute)
    screen: vec4<f32>,
    // x : échelle des dimensions mesurées en blocs (rayon / 25 sur le prototype de 1 024 blocs par
    // face, 2 aujourd'hui), y : taille d'un bloc en unités du monde, zw : la caméra dans le repère
    // du sol autour du joueur, en blocs modulo 1 024 (`ground_uv`)
    scales: vec4<f32>,
    // Météo au joueur : x = ciel voilé, y = sol mouillé, z = neige tombée sur le dessus des
    // blocs, w = éclair (weather.rs, `WeatherVisual`)
    weather: vec4<f32>,
    // Saisons : rougeur d'automne et dépouillement d'hiver des feuillus, au nord (x, y) puis au
    // sud (z, w)
    season: vec4<f32>,
    // Temps figé de la vision : x = part de l'effet (0 à 1), y = secondes depuis l'arrêt
    frozen: vec4<f32>,
    // Temps figé : position du héros (xyz), d'où partent les veines du Néant
    frozen_center: vec4<f32>,
    // Lumière des sorts (effects.rs, `Effects::lights`) : 4 lumières, chacune sa position et sa
    // portée (xyz, w ; portée 0 : éteinte) puis sa couleur déjà multipliée par sa force (rgb)
    spell_lights: array<vec4<f32>, 8>,
    // Météo, suite : x = brouillard, y = sable, z = blizzard, w = orage qui approche (0 à 1)
    weather_ext: vec4<f32>,
    // x = arc-en-ciel (0 à 1), y = vent (0 à 1, feuillages), z = temps réel en secondes, w = pluie qui tombe (0 à 1)
    weather_misc: vec4<f32>,
    // Ciel de nuit : x = rotation des étoiles (radians), y = moment de l'année, z = pluie
    // d'étoiles filantes (0 à 1), w = numéro de la nuit
    night_sky: vec4<f32>,
    // x = activité des aurores (0 à 1), y = éblouissement par les lumières alentour (0 à 1)
    night_extra: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

// Position à l'écran (NDC) d'un pixel de la passe 3D, depuis @builtin(position)
fn screen_ndc(pixel: vec2<f32>) -> vec2<f32> {
    let uv = pixel * camera.screen.xy;
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

// Direction du monde vue au point `ndc` de l'écran. Les coordonnées xyz de l'inverse d'une
// perspective ne dépendent pas de la profondeur : pas de division par w, qui au plan lointain
// (1 / z_far, des milliers de fois plus petit que 1 / z_near) n'est que du bruit d'arrondi et
// changeait parfois de signe (cases noires de la perspective aérienne aux coups de souris)
fn view_ray(ndc: vec2<f32>) -> vec3<f32> {
    return normalize((camera.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0)).xyz);
}

// Tramage avant l'écriture dans la cible HDR : en Rg11b10Ufloat, la mantisse n'a que 6 bits (5
// pour le bleu) et les dégradés lisses (ciel, brume) feraient des bandes. Un bruit de gradient
// entrelacé (Jimenez 2014), d'un pas de mantisse d'amplitude, les change en grain invisible.
// Sans effet en Rgba16Float (amplitude nulle).
fn quantization_dither(color: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let noise = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    return color * (1.0 + noise * camera.screen.z * vec3<f32>(1.0, 1.0, 2.0));
}

// --- Aplatissement de la planète vue du sol (renderer.rs, `planet_flattening`) ---

struct FlatPoint {
    // Position où le point est dessiné
    pos: vec3<f32>,
    // Rotation (axe × angle) qui amène le repère local vrai du point sur son repère dessiné
    rot: vec3<f32>,
};

// Redessine `p` sur un globe k fois plus grand, tangent à la vraie planète sous la caméra.
// L'angle au centre est réduit de façon à garder les distances le long du sol à toutes les
// altitudes, et l'altitude est conservée : seule la courbure au loin diminue. Le déplacement
// n'entre en jeu qu'au-delà de la portée de visée (flatten.z), où il fait encore moins d'un
// dixième de bloc : à portée de bras le dessin est exactement la vraie géométrie, celle de
// l'éclairage, des ombres, de la visée et des collisions.
fn flatten_point(p: vec3<f32>) -> FlatPoint {
    var out: FlatPoint;
    out.pos = p;
    out.rot = vec3<f32>(0.0);
    let extra = camera.flatten.x;
    if (extra <= 0.0) {
        return out;
    }
    let up = normalize(camera.camera_pos);
    let r = length(p);
    let d = p / max(r, 1e-6);
    let c = dot(up, d);
    let side = d - up * c;
    let s = length(side);
    if (s < 1e-7) {
        return out;
    }
    let t = side / s;
    let theta = atan2(s, c);
    let rho = r + extra;
    // Autour des antipodes, que le grand globe ne laisse jamais voir, les grands triangles du
    // relief lointain se retourneraient : ils sont rabattus au centre du grand globe, sous sa
    // surface
    if (theta > 0.8 * 3.14159265) {
        out.pos = -up * extra;
        return out;
    }
    let theta2 = theta * r / rho;
    // Centre du grand globe en -extra le long de `up` : ρ cos θ' - extra = r - 2ρ sin²(θ'/2),
    // écrit sans soustraire deux grands nombres
    let half = sin(0.5 * theta2);
    let flat = up * (r - 2.0 * rho * half * half) + t * (rho * sin(theta2));
    let w = smoothstep(camera.flatten.z, camera.flatten.w, theta * r);
    out.pos = mix(p, flat, w);
    out.rot = cross(up, t) * ((theta2 - theta) * w);
    return out;
}

// Tourne `v` de la rotation `rv` (axe × angle)
fn rotate_by(v: vec3<f32>, rv: vec3<f32>) -> vec3<f32> {
    let a = length(rv);
    if (a < 1e-9) {
        return v;
    }
    let k = rv / a;
    let ca = cos(a);
    return v * ca + cross(k, v) * sin(a) + k * (dot(k, v) * (1.0 - ca));
}

// Le ciel, la lumière du soleil et l'ambiance du jour viennent de l'atmosphère physique
// (atmosphere.wgsl). La scène est rendue en Rgba16Float puis convertie par le tonemapper (AgX par
// défaut) : seul le disque solaire, assez intense pour un bloom marqué, garde une échelle à part.
const HDR_SUN_DISK: f32 = 6.0;

// Clarté du jour et facteur de crépuscule vus depuis le sol, selon la hauteur du soleil
struct SkyFactors {
    daylight: f32,
    sunset: f32,
};

fn sky_factors(sun_up: f32) -> SkyFactors {
    var f: SkyFactors;
    // Transition naturelle vers la nuit dès que le soleil passe sous l'horizon
    f.daylight = clamp((sun_up + 0.06) / 0.18, 0.0, 1.0);
    // Soleil rasant l'horizon (-0.05 à +0.20)
    let sunset_raw = clamp(1.0 - abs(sun_up - 0.03) / 0.18, 0.0, 1.0);
    f.sunset = sunset_raw * clamp((sun_up + 0.06) / 0.10, 0.0, 1.0);
    return f;
}

// --- Temps figé de la vision ---

fn vein_hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn vein_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(mix(vein_hash(i), vein_hash(i + vec3<f32>(1.0, 0.0, 0.0)), u.x), mix(vein_hash(i + vec3<f32>(0.0, 1.0, 0.0)), vein_hash(i + vec3<f32>(1.0, 1.0, 0.0)), u.x), u.y);
    let b = mix(mix(vein_hash(i + vec3<f32>(0.0, 0.0, 1.0)), vein_hash(i + vec3<f32>(1.0, 0.0, 1.0)), u.x), mix(vein_hash(i + vec3<f32>(0.0, 1.0, 1.0)), vein_hash(i + vec3<f32>(1.0, 1.0, 1.0)), u.x), u.y);
    return mix(a, b, u.z);
}

fn vein_fbm(p: vec3<f32>) -> f32 {
    return vein_noise(p) * 0.55 + vein_noise(p * 2.1 + 3.7) * 0.3 + vein_noise(p * 4.3 - 1.3) * 0.15;
}

/// Veines du Néant (maquette validée, temps-fige.html) : filaments lumineux qui glissent, gagnent
/// le décor depuis le héros à 12 blocs par seconde, et qu'une pulsation parcourt toutes les 1,6 s
fn void_veins(world_pos: vec3<f32>) -> vec3<f32> {
    let t = camera.frozen.y;
    let block = camera.scales.y;
    // En blocs, autour du héros (la précision reste bonne loin du centre de la planète)
    let p = (world_pos - camera.frozen_center.xyz) / block;
    let d = length(p);
    let v = vein_fbm(p * 0.45 + vec3<f32>(t * 0.05, -t * 0.03, t * 0.04));
    let line = 1.0 - smoothstep(0.0, 0.045, abs(v - 0.5));
    let core = 1.0 - smoothstep(0.0, 0.02, abs(v - 0.5));
    let pulse = 0.55 + 0.45 * sin(d * 1.6 - t * 2.2);
    let reach = clamp((t * 12.0 - d) / 3.0, 0.0, 1.0);
    let ph = fract(t / 1.6);
    let ring = exp(-pow((d - ph * 22.0) * 0.6, 2.0)) * (1.0 - ph * 0.7);
    let beads = 0.55 + 0.45 * sin(vein_fbm(p * 1.3) * 18.0 - t * 7.0);
    // Couleur du Néant (#8C00FF, en linéaire)
    let lit = vec3<f32>(0.262, 0.0, 1.0) * line * (1.4 * pulse + 4.0 * ring * beads) + vec3<f32>(1.0, 0.9, 1.0) * core * ring * beads * 1.5;
    return lit * reach;
}


// Lumière que les sorts en cours jettent sur un point de normale `n` : elle décroît jusqu'à sa
// portée, plus forte sur les faces tournées vers elle
fn spell_light(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < 4u; i = i + 1u) {
        let at = camera.spell_lights[i * 2u];
        if (at.w <= 0.0) {
            continue;
        }
        let d = at.xyz - p;
        let dist = length(d);
        let fall = clamp(1.0 - dist / at.w, 0.0, 1.0);
        let facing = 0.3 + 0.7 * max(dot(n, d / max(dist, 1e-4)), 0.0);
        sum = sum + camera.spell_lights[i * 2u + 1u].rgb * (fall * fall * facing);
    }
    // Jamais assez pour délaver ce qu'elle éclaire
    return min(sum, vec3<f32>(1.2));
}

// --- Météo : brouillard, sable, blizzard, orage qui approche ---

// Clarté de l'air voilé autour du joueur : grise sous un ciel couvert, sombre la nuit, blanche à
// l'éclair
fn weather_veil_light() -> f32 {
    let sun_up = dot(normalize(camera.camera_pos), normalize(camera.light_dir));
    let daylight = sky_factors(sun_up).daylight;
    let day = 0.85 * (1.0 - 0.45 * camera.weather.x);
    return mix(0.02 * camera.lighting_params.z, day, daylight) + 1.2 * camera.weather.w;
}

// Couleur du voile : laiteuse (brouillard), ocre (sable), blanc bleuté (blizzard)
fn weather_veil_color() -> vec3<f32> {
    let w = camera.weather_ext;
    let total = w.x + w.y + w.z;
    let tint = (w.x * vec3<f32>(0.80, 0.83, 0.86) + w.y * vec3<f32>(0.80, 0.50, 0.24) + w.z * vec3<f32>(0.86, 0.89, 0.95)) / max(total, 1e-4);
    return tint * weather_veil_light();
}

// Brouillard, sable et blizzard : la surface à `dist` (unités du monde) de l'œil se fond dans le
// voile, à quelques dizaines de blocs au plus fort
fn weather_veil(color: vec3<f32>, dist: f32) -> vec3<f32> {
    let w = camera.weather_ext;
    let density = w.x / 30.0 + w.y / 26.0 + w.z / 40.0;
    if (density < 1e-5) {
        return color;
    }
    let amount = 1.0 - exp(-(dist / camera.scales.y) * density);
    return mix(color, weather_veil_color(), amount);
}

// Brume de nuit : un voile bleu-sarcelle, clair sous la Lune, qui monte avec la distance et
// détache les plans (les arbres proches restent nets, les rangées lointaines s'y effacent). Rien
// de jour. `dist` en unités du monde.
fn night_mist(color: vec3<f32>, dist: f32) -> vec3<f32> {
    let sun_up = dot(normalize(camera.camera_pos), normalize(camera.light_dir));
    let night = 1.0 - sky_factors(sun_up).daylight;
    if (night < 1e-3) {
        return color;
    }
    let blocks = dist / camera.scales.y;
    // Rien sous 10 blocs, à moitié vers 60 ; au plus 60 % de voile
    let amount = (1.0 - exp(-max(blocks - 10.0, 0.0) / 70.0)) * 0.6 * night * (1.0 - camera.frozen.x);
    let moon = clamp(camera.lighting_params.x, 0.0, 2.0) * (0.4 + 0.6 * camera.moon.w);
    let tint = vec3<f32>(0.030, 0.062, 0.085) * (0.6 + 0.4 * moon) * max(camera.lighting_params.z, 0.25);
    return mix(color, tint, amount);
}

// Le ciel dans le voile : entièrement caché à l'horizon, un peu moins au zénith
fn weather_veil_sky(color: vec3<f32>, up_dot: f32) -> vec3<f32> {
    let w = camera.weather_ext;
    let strength = clamp(max(max(w.x, w.y), w.z) * 1.15, 0.0, 1.0);
    if (strength < 1e-4) {
        return color;
    }
    let amount = strength * mix(1.0, 0.8, clamp(up_dot, 0.0, 1.0));
    return mix(color, weather_veil_color(), amount);
}

// Lumière d'avant l'orage : jaune-vert sombre, sous un ciel plombé
fn pre_storm_tint() -> vec3<f32> {
    return mix(vec3<f32>(1.0), vec3<f32>(0.86, 0.96, 0.52), camera.weather_ext.w * 0.85);
}

// Axes fixes du sol pour `ground_uv` : les deux axes du monde les plus couchés sous le joueur
// (ceux de la face du cube où il se trouve). Ils ne dépendent pas de la position exacte de la
// caméra : un repère qui tournerait avec elle ferait glisser les motifs du sol quand on bouge.
// Même choix côté CPU (renderer.rs, `ground_axes`).
fn ground_axes() -> mat2x3<f32> {
    let a = abs(camera.camera_pos);
    if (a.y >= a.x && a.y >= a.z) {
        return mat2x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0));
    }
    if (a.x >= a.z) {
        return mat2x3<f32>(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 0.0));
    }
    return mat2x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0));
}

// Coordonnées en blocs sur le sol, fixées au monde et assez précises pour des détails d'un
// dixième de bloc (la position absolue en f32 n'y suffit pas) : la position relative à la caméra
// sur des axes fixes, plus la caméra sur ces mêmes axes, calculée en f64 et ramenée sur une période
// de 1 024 blocs (renderer.rs). Ne vaut qu'à quelques centaines de blocs du joueur.
fn ground_uv(eye_rel: vec3<f32>) -> vec2<f32> {
    let axes = ground_axes();
    let block = camera.scales.y;
    return vec2<f32>(dot(eye_rel, axes[0]), dot(eye_rel, axes[1])) / block + camera.scales.zw;
}

// Force des aurores au-dessus du joueur (0 à 1) : leur activité, près des pôles, plus en hiver ;
// forcées partout par `/sky aurora` (activité 2). Un ciel voilé les cache.
fn aurora_strength() -> f32 {
    let lat = normalize(camera.camera_pos).y;
    let polar = smoothstep(0.55, 0.85, abs(lat));
    let winter = select(camera.season.w, camera.season.y, lat > 0.0);
    let forced = step(1.5, camera.night_extra.x);
    let veiled = 1.0 - clamp(camera.weather.x * 1.3, 0.0, 1.0);
    // Jusqu'à 1 les nuits ordinaires, 1,45 une grande aurore, 1,6 forcée
    let level = select(min(camera.night_extra.x, 1.45), 1.6, forced > 0.5);
    return level * max(polar, forced) * max(0.55 + 0.45 * winter, forced) * veiled;
}

// Lueur des aurores sur le sol, l'eau et les nuages : vert pâle, à peu près l'éclat d'un quartier
// de lune, qui vient du ciel côté pôle. `n` : la normale, `up` : le zénith au point.
fn aurora_ambient(n: vec3<f32>, up: vec3<f32>) -> vec3<f32> {
    let s = aurora_strength();
    if (s < 0.01) {
        return vec3<f32>(0.0);
    }
    var pole = vec3<f32>(0.0, select(-1.0, 1.0, normalize(camera.camera_pos).y >= 0.0), 0.0);
    pole = pole - up * dot(pole, up);
    pole = select(normalize(pole), vec3<f32>(1.0, 0.0, 0.0), length(pole) < 1e-3);
    // Le ciel vers le pôle, à 30° au-dessus de l'horizon : les faces tournées vers lui en prennent plus
    let from_sky = normalize(pole * 0.87 + up * 0.5);
    let wrap = clamp(dot(n, from_sky) * 0.5 + 0.5, 0.0, 1.0);
    let pulse = 0.85 + 0.15 * sin(camera.weather_misc.z * 0.35);
    return vec3<f32>(0.16, 0.42, 0.30) * (0.025 + 0.045 * wrap) * s * pulse;
}
