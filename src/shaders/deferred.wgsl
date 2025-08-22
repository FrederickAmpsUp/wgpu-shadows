struct Uniforms {
	sun_dir: vec3<f32>,
	_padding0: f32,
	sun_intensity: vec3<f32>,
	_padding1: f32,
	do_srgb_conversion: u32
};

struct ShadowProjUniforms {
	shadow_viewproj: mat4x4<f32>
};

@group(0) @binding(0)
var gb_albedo: texture_2d<f32>;
@group(0) @binding(1)
var gb_normal: texture_2d<f32>;
@group(0) @binding(2)
var gb_position: texture_2d<f32>;
@group(0) @binding(3)
var shadow_depth: texture_depth_2d;
@group(0) @binding(4)
var shadow_sampler: sampler_comparison;

@group(1) @binding(0)
var<uniform> uniforms: Uniforms;
@group(1) @binding(1)
var<uniform> shadow_proj_uniforms: ShadowProjUniforms;

struct VertexOutput {
	@builtin(position) clip_position: vec4<f32>,
};

@vertex
fn vs_main(
	@builtin(vertex_index) i: u32
) -> VertexOutput {
	var out: VertexOutput;

	const positions = array<vec2<f32>, 6>(
		vec2<f32>(1.0, 0.0),
		vec2<f32>(0.0, 1.0),
		vec2<f32>(0.0, 0.0),
		vec2<f32>(1.0, 0.0),
		vec2<f32>(1.0, 1.0),
		vec2<f32>(0.0, 1.0),
	);

	let position = positions[i % 6];

	out.clip_position = vec4<f32>(position * 2.0 - 1.0, 0.0, 1.0);
	return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
	let tex_coord = vec2<i32>(floor(in.clip_position.xy));

	let lbedo = textureLoad(gb_albedo, tex_coord, 0);

	const SKY = vec3<f32>(0.1, 0.2, 0.8);

	let albedo = lbedo.xyz;
	let normal = textureLoad(gb_normal, tex_coord, 0).xyz;
	let position = textureLoad(gb_position, tex_coord, 0).xyz;

	let lambert = max(0.0, dot(normal, normalize(uniforms.sun_dir)));
	let ambient = SKY;

	let shadow_clip = (shadow_proj_uniforms.shadow_viewproj * vec4<f32>(position+normal*0.05, 1.0));
	var shadow_uv: vec2<f32> = (shadow_clip.xy) * 0.5 + 0.5;
	shadow_uv.y = 1.0 - shadow_uv.y;

	let shadow_occlusion = textureSampleCompare(
		shadow_depth,
		shadow_sampler,
		shadow_uv,
		(shadow_clip.z / shadow_clip.w)
	);


	let direct = uniforms.sun_intensity * lambert * shadow_occlusion;

	let light = albedo * (direct + ambient);

	var color = fbct_transform(light);

	if (lbedo.w < 0.99) {
		color = SKY;
	}

	if (uniforms.do_srgb_conversion != 0) {
		color = pow(color, vec3<f32>(0.4545));
	}

	return vec4<f32>(color, 1.0);
}

const FBCT_DESATURATION: f32 = 0.02;
const FBCT_EXPOSURE: f32 = 1.0;

const FBCT_RED_BIAS: f32 = 1.0;
const FBCT_GRN_BIAS: f32 = 1.0;
const FBCT_BLU_BIAS: f32 = 1.0;

const fbct_color_matrix: mat4x4<f32> = 
mat4x4<f32>(
    FBCT_RED_BIAS, FBCT_GRN_BIAS*FBCT_DESATURATION, FBCT_BLU_BIAS*FBCT_DESATURATION, 0.00,
    FBCT_RED_BIAS*FBCT_DESATURATION, FBCT_GRN_BIAS, FBCT_BLU_BIAS*FBCT_DESATURATION, 0.00,
    FBCT_RED_BIAS*FBCT_DESATURATION, FBCT_GRN_BIAS*FBCT_DESATURATION, FBCT_BLU_BIAS, 0.00,
    0.0, 0.0, 0.0, FBCT_EXPOSURE

);

fn fbct_transform(color: vec3<f32>) -> vec3<f32> {
    let mmr = (vec4<f32>(color, 1) * fbct_color_matrix);
    var cc = mmr.xyz * mmr.w;
    
    cc = cc / (cc + 1.0);
    
    return cc;
}
