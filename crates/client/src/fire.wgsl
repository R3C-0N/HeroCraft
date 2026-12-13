// =========================================================================
// HeroCraft - Flammes des feux (fire_render.rs)
// Feu de Doom en 3D : chaque variante est un maillage de cubes (leurs faces visibles), en
// cellules d'un quart de bloc ; chaque feu en est une copie, posée par son repère (origine et
// trois axes d'une cellule). Opaque, sans éclairage : la couleur vient de la chaleur de la
// cellule, poussée au-delà de 1 pour que le bloom fasse luire le cœur.
// =========================================================================

#import herocraft::common::{camera, flatten_point}

// Lueur au plus chaud (cœur blanc-jaune), au plus froid (pointes rouges)
const GLOW_HOT: f32 = 4.0;
const GLOW_COLD: f32 = 1.1;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_fire(
    // Coin du cube, en cellules depuis le pied du feu
    @location(0) local: vec3<f32>,
    // Couleur de la cellule (ombrée selon la face) et chaleur de 0 à 1
    @location(1) color: vec4<f32>,
    // Pied du feu dans le monde, et taille des flammes (0 à 1)
    @location(2) origin: vec4<f32>,
    // Une cellule le long de chaque axe du bloc (x, haut, z)
    @location(3) axis_x: vec4<f32>,
    @location(4) axis_y: vec4<f32>,
    @location(5) axis_z: vec4<f32>,
) -> VertexOutput {
    let level = origin.w;
    // Un feu qui naît ou s'éteint est plus bas et un peu plus étroit, et plus sombre
    let height = 0.25 + 0.75 * level;
    let width = 0.7 + 0.3 * level;
    let p = origin.xyz + axis_x.xyz * (local.x * width) + axis_y.xyz * (local.y * height) + axis_z.xyz * (local.z * width);
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(flatten_point(p).pos, 1.0);
    let glow = mix(GLOW_COLD, GLOW_HOT, color.a * color.a);
    out.color = color.rgb * glow * (0.4 + 0.6 * level);
    return out;
}

@fragment
fn fs_fire(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
