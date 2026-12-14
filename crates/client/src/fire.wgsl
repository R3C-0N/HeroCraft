// =========================================================================
// HeroCraft - Flammes des feux (fire_render.rs)
// Feu de Doom en 3D : chaque variante est un maillage de cubes (leurs faces visibles), en
// cellules d'un seizième de bloc (le texel des blocs) ; chaque feu en est une copie, posée par
// son repère (coin de la grille et trois axes d'une cellule). Opaque, sans éclairage : la couleur vient de la chaleur de la
// cellule, poussée au-delà de 1 pour que le bloom fasse luire le cœur.
// =========================================================================

#import herocraft::common::{camera, flatten_point}

// Lueur au plus chaud (cœur blanc-jaune), au plus froid (pointes rouges)
const GLOW_HOT: f32 = 4.0;
const GLOW_COLD: f32 = 1.1;
// Centre de la grille des flammes, en cellules (fire_render.rs : W / 2, D / 2)
const CENTER: vec2<f32> = vec2<f32>(16.0, 16.0);
// Ombre de chaque face, dans l'ordre de FACES (fire_render.rs) : +x, -x, +y, -y, +z, -z
const SHADE = array<f32, 6>(0.8, 0.8, 1.0, 0.45, 0.62, 0.62);

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_fire(
    // Coin du cube, en cellules depuis le coin de la grille, et numéro de sa face
    @location(0) local: vec4<u32>,
    // Couleur de la cellule et chaleur de 0 à 1
    @location(1) color: vec4<f32>,
    // Coin de la grille dans le monde, et taille des flammes (0 à 1)
    @location(2) origin: vec4<f32>,
    // Une cellule le long de chaque axe de la grille (x, haut, z). En `axis_x.w`, la hauteur des
    // flammes selon le combustible (1 : la plus haute) ; en `axis_z.w`, 1 pour des flammes
    // contre une paroi (le plan x = 8 de la grille)
    @location(3) axis_x: vec4<f32>,
    @location(4) axis_y: vec4<f32>,
    @location(5) axis_z: vec4<f32>,
) -> VertexOutput {
    let level = origin.w;
    // Un feu qui naît ou s'éteint est plus bas et un peu plus étroit, et plus sombre
    let height = (0.25 + 0.75 * level) * axis_x.w;
    let width = 0.7 + 0.3 * level;
    let wall = axis_z.w > 0.5;
    let l = vec3<f32>(local.xyz);
    // Rétrécies autour de l'axe du feu, pas du coin de la grille ; contre une paroi, elles
    // restent collées à elle
    var xz = CENTER + (l.xz - CENTER) * width;
    if (wall) {
        xz.x = l.x;
    }
    let p = origin.xyz + axis_x.xyz * xz.x + axis_y.xyz * (l.y * height) + axis_z.xyz * xz.y;
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(flatten_point(p).pos, 1.0);
    let glow = mix(GLOW_COLD, GLOW_HOT, color.a * color.a);
    out.color = color.rgb * SHADE[min(local.w, 5u)] * glow * (0.4 + 0.6 * level);
    return out;
}

@fragment
fn fs_fire(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
