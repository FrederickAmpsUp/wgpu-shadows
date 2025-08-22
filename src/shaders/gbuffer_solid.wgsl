struct Uniforms {
	camera_viewproj: mat4x4<f32>
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

struct VertexInput {
	@location(0) position: vec3<f32>,
	@location(1) normal: vec3<f32>
};

struct VertexOutput {
	@builtin(position) clip_position: vec4<f32>,
	@location(0) normal: vec3<f32>,
	@location(1) position: vec3<f32>
};

struct GBuffer {
	@location(0) albedo: vec4<f32>,
	@location(1) normal: vec4<f32>,
	@location(2) position: vec4<f32>
}

@vertex
fn vs_main(
	model: VertexInput
) -> VertexOutput {
	var out: VertexOutput;

	out.clip_position = uniforms.camera_viewproj * vec4<f32>(model.position, 1);
	out.position = model.position;
	out.normal = model.normal;
	return out;
}

@fragment
fn fs_main(in: VertexOutput) -> GBuffer {
	var out: GBuffer;

	out.albedo = vec4<f32>(0.5, 0.5, 0.5, 1.0);
	out.normal = vec4<f32>(in.normal, 1.0);
	out.position = vec4<f32>(in.position, 1.0);
	
	return out;
}
