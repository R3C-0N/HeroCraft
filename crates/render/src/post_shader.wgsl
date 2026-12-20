// =========================================================================
// HeroCraft - Post-traitement HDR (WGSL)
// - Bloom à la Call of Duty (Jimenez 2014) : chaîne de downsample 13 taps puis upsample en tente 3x3
// - Seuil doux (knee) et moyenne de Karis sur le premier niveau contre les lucioles
// - Composition : exposition, tonemapper (écrêtage, épaule douce, ACES, AgX) et tramage 8 bits
// =========================================================================

struct PostUniform {
    // x : exposition linéaire (2^EV), y : intensité du bloom, z : seuil, w : largeur du genou
    params: vec4<f32>,
    // x : tonemapper (0 écrêtage, 1 épaule douce, 2 ACES, 3 AgX), y : 1 si la swapchain n'encode pas en sRGB,
    // z : ciel voilé par la météo (f32 en bits), qui ternit les couleurs
    mode: vec4<u32>,
    // Temps figé (vision) : x part de l'effet (0 à 1), y horloge en secondes, z largeur / hauteur
    frozen: vec4<f32>,
    // Éclat de l'écran après un gros coup : rgb couleur linéaire, a part
    flash: vec4<f32>,
    // Bords de l'écran assombris et teintés (ultimes) : rgb couleur linéaire, a part
    vignette: vec4<f32>,
    // Lignes de vitesse (ruées, bonds) : x part, y horloge en secondes, z largeur / hauteur
    speed: vec4<f32>,
    // Onde qui déforme l'air : centre à l'écran (xy), rayon en hauteurs d'image (z), force (w)
    wave: vec4<f32>,
    // Mise en scène d'un gros coup : x = monde assombri, y = image d'impact, z = couleurs
    // séparées et flou radial
    drama: vec4<f32>,
    // x : étalonnage de nuit (déjà dosé par la nuit), y : vignettage
    grade: vec4<f32>,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> post: PostUniform;
// Niveau 0 du bloom, lu seulement par la composition
@group(0) @binding(3) var bloom_tex: texture_2d<f32>;

struct FullscreenOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0)
    );
    let p = pos[vertex_index];
    var out: FullscreenOutput;
    out.clip_pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Écarte NaN, infinis et valeurs négatives : un seul pixel invalide se propagerait à tout le bloom
fn sanitize(c: vec3<f32>) -> vec3<f32> {
    let finite = all(c == c) && all(abs(c) < vec3<f32>(65000.0));
    return select(vec3<f32>(0.0), clamp(c, vec3<f32>(0.0), vec3<f32>(256.0)), finite);
}

// Downsample 13 taps : 4 carrés de 4 texels qui se recouvrent plus un central (sans crénelage)
fn downsample13(uv: vec2<f32>, texel: vec2<f32>) -> array<vec3<f32>, 13> {
    var s: array<vec3<f32>, 13>;
    s[0] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>(-2.0, -2.0), 0.0).rgb;
    s[1] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 0.0, -2.0), 0.0).rgb;
    s[2] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 2.0, -2.0), 0.0).rgb;
    s[3] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>(-2.0,  0.0), 0.0).rgb;
    s[4] = textureSampleLevel(src_tex, src_sampler, uv, 0.0).rgb;
    s[5] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 2.0,  0.0), 0.0).rgb;
    s[6] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>(-2.0,  2.0), 0.0).rgb;
    s[7] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 0.0,  2.0), 0.0).rgb;
    s[8] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 2.0,  2.0), 0.0).rgb;
    s[9] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>(-1.0, -1.0), 0.0).rgb;
    s[10] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 1.0, -1.0), 0.0).rgb;
    s[11] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>(-1.0,  1.0), 0.0).rgb;
    s[12] = textureSampleLevel(src_tex, src_sampler, uv + texel * vec2<f32>( 1.0,  1.0), 0.0).rgb;
    return s;
}

fn src_texel() -> vec2<f32> {
    return 1.0 / vec2<f32>(textureDimensions(src_tex, 0));
}

// Seuil doux : seule la part au-dessus du seuil alimente le bloom, avec une transition quadratique
fn soft_threshold(c: vec3<f32>) -> vec3<f32> {
    let threshold = post.params.z;
    let knee = max(post.params.w, 1e-4);
    let brightness = max(c.r, max(c.g, c.b));
    var soft = clamp(brightness - threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee);
    let contribution = max(soft, brightness - threshold) / max(brightness, 1e-4);
    return c * contribution;
}

// Premier niveau : seuil puis moyenne de Karis par groupe (pondérée par 1 / (1 + luminance))
@fragment
fn fs_prefilter(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let s = downsample13(in.uv, src_texel());
    var t: array<vec3<f32>, 13>;
    for (var i = 0; i < 13; i++) {
        t[i] = soft_threshold(sanitize(s[i]));
    }
    let g0 = (t[9] + t[10] + t[11] + t[12]) * 0.25;
    let g1 = (t[0] + t[1] + t[3] + t[4]) * 0.25;
    let g2 = (t[1] + t[2] + t[4] + t[5]) * 0.25;
    let g3 = (t[3] + t[4] + t[6] + t[7]) * 0.25;
    let g4 = (t[4] + t[5] + t[7] + t[8]) * 0.25;
    let w0 = 0.5 / (1.0 + luminance(g0));
    let w1 = 0.125 / (1.0 + luminance(g1));
    let w2 = 0.125 / (1.0 + luminance(g2));
    let w3 = 0.125 / (1.0 + luminance(g3));
    let w4 = 0.125 / (1.0 + luminance(g4));
    let c = (g0 * w0 + g1 * w1 + g2 * w2 + g3 * w3 + g4 * w4) / (w0 + w1 + w2 + w3 + w4);
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_downsample(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let s = downsample13(in.uv, src_texel());
    var c = (s[9] + s[10] + s[11] + s[12]) * 0.125;
    c += (s[0] + s[2] + s[6] + s[8]) * 0.03125;
    c += (s[1] + s[3] + s[5] + s[7]) * 0.0625;
    c += s[4] * 0.125;
    return vec4<f32>(c, 1.0);
}

// Upsample en tente 3x3, ajouté (blend additif) au niveau plus fin déjà rempli par le downsample
@fragment
fn fs_upsample(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let d = src_texel();
    var c = textureSampleLevel(src_tex, src_sampler, in.uv, 0.0).rgb * 4.0;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>(-d.x, 0.0), 0.0).rgb * 2.0;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>( d.x, 0.0), 0.0).rgb * 2.0;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>(0.0, -d.y), 0.0).rgb * 2.0;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>(0.0,  d.y), 0.0).rgb * 2.0;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>(-d.x, -d.y), 0.0).rgb;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>( d.x, -d.y), 0.0).rgb;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>(-d.x,  d.y), 0.0).rgb;
    c += textureSampleLevel(src_tex, src_sampler, in.uv + vec2<f32>( d.x,  d.y), 0.0).rgb;
    return vec4<f32>(c / 16.0, 1.0);
}

// --- Tonemappers (entrée et sortie en sRGB linéaire) ---

// Identique à l'ancien rendu sous `knee`, puis compression exponentielle vers 1.0
fn tonemap_soft_shoulder(c: vec3<f32>) -> vec3<f32> {
    let knee = 0.8;
    let over = max(c - vec3<f32>(knee), vec3<f32>(0.0));
    let compressed = knee + (1.0 - knee) * (1.0 - exp(-over / (1.0 - knee)));
    return select(c, vec3<f32>(compressed), c > vec3<f32>(knee));
}

// ACES ajusté par Stephen Hill (RRT + ODT), espace de travail sRGB linéaire
fn tonemap_aces(c: vec3<f32>) -> vec3<f32> {
    let input_mat = mat3x3<f32>(
        vec3<f32>(0.59719, 0.07600, 0.02840),
        vec3<f32>(0.35458, 0.90834, 0.13383),
        vec3<f32>(0.04823, 0.01566, 0.83777),
    );
    let output_mat = mat3x3<f32>(
        vec3<f32>( 1.60475, -0.10208, -0.00327),
        vec3<f32>(-0.53108,  1.10813, -0.07276),
        vec3<f32>(-0.07367, -0.00605,  1.07602),
    );
    let v = input_mat * c;
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return clamp(output_mat * (a / b), vec3<f32>(0.0), vec3<f32>(1.0));
}

// AgX (Troy Sobotka), approximation polynomiale de Benjamin Wrensch, look « punchy »
fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

fn tonemap_agx(c: vec3<f32>) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
    );
    let agx_mat_inv = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
    );
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    var v = agx_mat * max(c, vec3<f32>(1e-10));
    v = clamp(log2(v), vec3<f32>(min_ev), vec3<f32>(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    v = agx_contrast(v);
    // Look « punchy » de Blender : contraste (puissance 1.35) puis saturation 1.4
    v = pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.35));
    let luma = luminance(v);
    v = luma + 1.4 * (v - luma);
    v = agx_mat_inv * v;
    // La courbe sort des valeurs encodées pour l'affichage : retour en linéaire pour la swapchain sRGB
    return pow(clamp(v, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// Bruit de gradient entrelacé (Jimenez) : casse les bandes des dégradés du ciel en 8 bits
fn interleaved_gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn frozen_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn frozen_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(frozen_hash(i), frozen_hash(i + vec2<f32>(1.0, 0.0)), u.x), mix(frozen_hash(i + vec2<f32>(0.0, 1.0)), frozen_hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

/// Le temps figé : couleurs vidées puis teintes de violet (ombres d'encre, lumières lilas), bords
/// assombris par le Néant qui ondule lentement avec un liseré qui luit, onde à l'arrêt du temps, et
/// grain immobile (le temps ne passe plus)
fn time_frozen(c: vec3<f32>, uv: vec2<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let amount = post.frozen.x;
    let t = post.frozen.y;
    let p = (uv - 0.5) * vec2<f32>(post.frozen.z, 1.0);
    let r = length(p);
    let angle = atan2(p.y, p.x);
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let vio = vec3<f32>(0.549, 0.0, 1.0);
    var v = mix(vio * 0.07, mix(vec3<f32>(1.0), vio, 0.3), smoothstep(0.0, 1.0, pow(l, 0.85)));
    v = mix(v, c * mix(vec3<f32>(1.0), vio, 0.6), 0.3);
    // Le Néant ronge les bords : une frontière qui ondule (bruit sur l'angle, qui dérive lentement)
    // Le halo vit : sa frontière ondule et respire, des flammèches de lumière en font le tour
    let n = frozen_noise(vec2<f32>(angle * 3.0 + t * 0.4, t * 0.6)) * 0.7 + frozen_noise(vec2<f32>(angle * 9.0 - t * 0.8, t * 0.5)) * 0.3;
    let edge = 0.62 + 0.1 * n + 0.025 * sin(t * 1.6) + (1.0 - amount) * 0.6;
    let void_dark = smoothstep(edge - 0.05, edge + 0.22, r);
    v *= 1.0 - 0.55 * void_dark;
    let rim = exp(-pow((r - edge) * 30.0, 2.0));
    let flames = 0.5 + 0.5 * sin(angle * 3.0 - t * 2.2) * sin(angle * 5.0 + t * 1.3);
    let flicker = 0.75 + 0.25 * frozen_noise(vec2<f32>(angle * 12.0, t * 6.0));
    let rim2 = exp(-pow((r - edge - 0.05 - 0.02 * sin(t * 2.0 + angle * 4.0)) * 45.0, 2.0));
    v += vio * (rim * (0.35 + 0.6 * flames) * flicker + rim2 * 0.25 * flames);
    // L'onde qui part du centre quand le temps s'arrête
    let wave = exp(-pow((r - amount * 1.1) * 9.0, 2.0)) * (1.0 - amount) * 4.0 * amount;
    v += mix(vio, vec3<f32>(1.0), 0.25) * wave;
    // Grain figé : il ne bouge pas, comme le reste
    v += (frozen_hash(floor(pixel * 0.5)) - 0.5) * 0.02;
    return mix(c, clamp(v, vec3<f32>(0.0), vec3<f32>(1.0)), amount);
}

/// Effets d'écran des compétences : bords teintés d'une ultime, lignes de vitesse, éclat d'un
/// gros coup (dans cet ordre, l'éclat par-dessus tout)
/// Étalonnage de nuit, comme un film : ombres tirées vers le sarcelle, lumières (feux, braises)
/// vers l'orangé, saturation un peu relevée ; puis bords doucement assombris
fn night_grade(c_in: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    var c = c_in;
    let k = post.grade.x;
    if k > 0.0 {
        let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        let shadows = 1.0 - smoothstep(0.0, 0.35, l);
        // L'ambre seulement sur les lumières déjà chaudes (feu, lanternes) : la Lune reste blanche
        let warm = smoothstep(0.0, 0.25, (c.r - c.b) / max(l, 1e-4));
        let highlights = smoothstep(0.25, 0.9, l) * warm;
        let teal = vec3<f32>(0.55, 1.08, 1.12);
        let amber = vec3<f32>(1.12, 0.98, 0.80);
        var graded = c * mix(vec3<f32>(1.0), teal, shadows) * mix(vec3<f32>(1.0), amber, highlights);
        // Les noirs se relèvent un peu dans le sarcelle : la nuit reste lisible
        graded += vec3<f32>(0.001, 0.004, 0.005) * shadows;
        let gl = dot(graded, vec3<f32>(0.2126, 0.7152, 0.0722));
        graded = gl + 1.15 * (graded - gl);
        c = mix(c, max(graded, vec3<f32>(0.0)), k);
    }
    if post.grade.y > 0.0 {
        let p = (uv - 0.5) * vec2<f32>(post.speed.z, 1.0);
        let r = length(p);
        c *= 1.0 - post.grade.y * smoothstep(0.45, 1.05, r);
    }
    return c;
}

fn skill_screen_fx(c_in: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    var c = c_in;
    let p = (uv - 0.5) * vec2<f32>(post.speed.z, 1.0);
    let r = length(p);
    // Bords assombris, et la couleur de l'ultime qui monte des coins
    if post.vignette.a > 0.0 {
        // Un cadre net : le milieu de l'image reste intact, les bords battent doucement
        let beat = 0.92 + 0.08 * sin(post.speed.y * 5.0);
        let edge = pow(smoothstep(0.52, 0.98, r * beat), 1.4) * post.vignette.a;
        let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        let tinted = post.vignette.rgb * (0.35 + 1.2 * l);
        c = mix(c, tinted * (1.0 - 0.35 * edge), min(edge * 1.3, 1.0));
    }
    // Lignes de vitesse : des traits fins qui partent du centre, renouvelés sans cesse
    if post.speed.x > 0.0 {
        let angle = atan2(p.y, p.x);
        let slot = floor(angle * 38.0);
        let frame = floor(post.speed.y * 24.0);
        let pick = frozen_hash(vec2<f32>(slot, frame));
        let within = abs(fract(angle * 38.0) - 0.5);
        let line = step(0.72, pick) * (1.0 - smoothstep(0.08, 0.22, within));
        let reach = smoothstep(0.28 + 0.25 * frozen_hash(vec2<f32>(slot, frame + 7.0)), 0.95, r);
        c = mix(c, vec3<f32>(1.0), line * reach * post.speed.x * 0.8);
    }
    // Bandes noires d'une mini-cinématique : l'image passe en format cinéma
    if post.speed.w > 0.0 {
        let bar = 0.12 * post.speed.w;
        if uv.y < bar || uv.y > 1.0 - bar {
            c = vec3<f32>(0.0);
        }
    }
    // Éclat : l'image se noie un instant dans la couleur du coup
    if post.flash.a > 0.0 {
        c = mix(c, post.flash.rgb, post.flash.a * 0.75) + post.flash.rgb * post.flash.a * 0.25;
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_composite(in: FullscreenOutput) -> @location(0) vec4<f32> {
    // Onde d'un gros coup : l'image se tord le long d'un anneau qui s'élargit
    var uv = in.uv;
    var wave_glow = 0.0;
    if post.wave.w > 0.0 {
        let aspect = post.speed.z;
        let d = (in.uv - post.wave.xy) * vec2<f32>(aspect, 1.0);
        let r = length(d);
        let width = 0.05 + 0.08 * post.wave.z;
        let ring = exp(-pow((r - post.wave.z) / width, 2.0));
        uv = in.uv - (d / max(r, 1e-4)) / vec2<f32>(aspect, 1.0) * ring * post.wave.w * 0.09;
        // Le front de l'onde brille un peu : l'air chauffé
        wave_glow = ring * post.wave.w * 0.28;
    }
    var hdr = sanitize(textureSampleLevel(src_tex, src_sampler, uv, 0.0).rgb);
    // Gros impact : l'image file vers le centre et ses couleurs se séparent vers les bords
    if post.drama.z > 0.0 {
        let to_center = (vec2<f32>(0.5) - uv) * 0.045 * post.drama.z;
        var blur = hdr;
        for (var i = 1; i <= 4; i = i + 1) {
            blur = blur + sanitize(textureSampleLevel(src_tex, src_sampler, uv + to_center * f32(i) * 0.25, 0.0).rgb);
        }
        hdr = blur / 5.0;
        let split = (uv - 0.5) * 0.014 * post.drama.z;
        hdr.r = sanitize(textureSampleLevel(src_tex, src_sampler, uv + split, 0.0).rgb).r;
        hdr.b = sanitize(textureSampleLevel(src_tex, src_sampler, uv - split, 0.0).rgb).b;
    }
    // Un gros sort se prépare : le monde s'assombrit et pâlit, seules les lueurs restent vives
    if post.drama.x > 0.0 {
        let l = dot(hdr, vec3<f32>(0.2126, 0.7152, 0.0722));
        let keep = smoothstep(1.0, 2.5, l * post.params.x);
        let dim = mix(hdr, vec3<f32>(l) * vec3<f32>(0.55, 0.5, 0.8), 0.7) * 0.3;
        hdr = mix(hdr, dim, post.drama.x * (1.0 - keep));
    }
    // Temps figé : léger dédoublement des couleurs vers les bords, comme une image arrêtée
    if post.frozen.x > 0.0 {
        let shift = (uv - 0.5) * 0.006 * post.frozen.x;
        hdr.r = sanitize(textureSampleLevel(src_tex, src_sampler, uv + shift, 0.0).rgb).r;
        hdr.b = sanitize(textureSampleLevel(src_tex, src_sampler, uv - shift, 0.0).rgb).b;
    }
    let bloom = textureSampleLevel(bloom_tex, src_sampler, uv, 0.0).rgb;
    var c = (hdr * (1.0 + wave_glow) + bloom * post.params.y) * post.params.x;
    // Temps couvert : lumière grise et diffuse, couleurs ternies (le ciel bleu devient gris)
    let overcast = bitcast<f32>(post.mode.z);
    c = mix(c, vec3<f32>(dot(c, vec3<f32>(0.3, 0.5, 0.2))) * vec3<f32>(0.95, 0.98, 1.0), 0.6 * overcast);

    var mapped: vec3<f32>;
    switch post.mode.x {
        case 0u: { mapped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)); }
        case 2u: { mapped = tonemap_aces(c); }
        case 3u: { mapped = tonemap_agx(c); }
        default: { mapped = tonemap_soft_shoulder(c); }
    }

    if post.frozen.x > 0.0 {
        mapped = time_frozen(mapped, in.uv, in.clip_pos.xy);
    }
    // Image d'impact façon anime : un dessin à l'encre sur fond blanc. Les contours viennent des
    // écarts de luminance (en échelle logarithmique, pour qu'un corps dans l'ombre garde les
    // siens) ; seules les ombres profondes restent pleines
    // Un coup ordinaire (image d'impact à demi, sous 0,5) n'a pas l'encre, qui délave l'image :
    // il serre plutôt le contraste et pousse les couleurs le temps d'un battement
    if post.drama.y > 0.0 && post.drama.y < 0.5 {
        let k = min(post.drama.y * 5.0, 1.0);
        let l = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
        let saturated = mix(vec3<f32>(l), mapped, 1.0 + 0.2 * k);
        let curved = clamp((saturated - 0.5) * (1.0 + 0.35 * k) + 0.5 - 0.05 * k, vec3<f32>(0.0), vec3<f32>(1.0));
        mapped = curved;
    }
    if post.drama.y >= 0.5 {
        let l = dot(mapped, vec3<f32>(0.2126, 0.7152, 0.0722));
        let px = 1.5 / vec2<f32>(textureDimensions(src_tex));
        let lum = vec3<f32>(0.2126, 0.7152, 0.0722);
        let lx0 = log2(dot(sanitize(textureSampleLevel(src_tex, src_sampler, uv - vec2<f32>(px.x, 0.0), 0.0).rgb), lum) + 0.01);
        let lx1 = log2(dot(sanitize(textureSampleLevel(src_tex, src_sampler, uv + vec2<f32>(px.x, 0.0), 0.0).rgb), lum) + 0.01);
        let ly0 = log2(dot(sanitize(textureSampleLevel(src_tex, src_sampler, uv - vec2<f32>(0.0, px.y), 0.0).rgb), lum) + 0.01);
        let ly1 = log2(dot(sanitize(textureSampleLevel(src_tex, src_sampler, uv + vec2<f32>(0.0, px.y), 0.0).rgb), lum) + 0.01);
        let edge = smoothstep(0.45, 0.9, length(vec2<f32>(lx1 - lx0, ly1 - ly0)));
        let paper = smoothstep(0.03, 0.07, l) * (1.0 - edge);
        let ink = mix(vec3<f32>(0.02, 0.01, 0.03), vec3<f32>(1.0, 0.98, 0.94), paper);
        mapped = mix(mapped, ink, post.drama.y);
    }
    mapped = night_grade(mapped, in.uv);
    mapped = skill_screen_fx(mapped, in.uv);

    // Tramage d'un demi-pas de quantification, appliqué dans l'espace encodé
    let noise = interleaved_gradient_noise(in.clip_pos.xy) - 0.5;
    let encoded = clamp(linear_to_srgb(mapped) + noise / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
    let out_rgb = select(srgb_to_linear(encoded), encoded, post.mode.y == 1u);
    return vec4<f32>(out_rgb, 1.0);
}
