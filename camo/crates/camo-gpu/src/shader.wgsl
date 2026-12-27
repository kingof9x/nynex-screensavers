// The tiny program that runs on the graphics card ("shader"), written in WGSL,
// wgpu's shading language.
//
// The CPU sends a list of corners ("vertices"). Every 3 corners make a triangle,
// and every quad from the draw list is 2 triangles. For each corner the
// `vs_main` function says where it goes on screen; the card then fills in the
// triangle and runs `fs_main` once per pixel to pick its colour from a picture.

// Data that is the same for every corner: the screen size in pixels.
struct Screen {
    size: vec2<f32>,
    _pad: vec2<f32>,  // the card wants 16-byte blocks
};

@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;

// What each corner carries from the CPU.
struct VertexIn {
    @location(0) pos: vec2<f32>,   // screen position in pixels
    @location(1) uv: vec2<f32>,    // position in the picture, 0..1
};

// What is passed on to the pixel stage.
struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    // Screen pixels -> "clip space", which runs from -1 to 1 with y pointing up.
    let p = v.pos / screen.size * 2.0 - vec2<f32>(1.0, 1.0);
    out.clip = vec4<f32>(p.x, -p.y, 0.0, 1.0);
    out.uv = v.uv;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // The pictures are stored "premultiplied" (colour already multiplied by
    // alpha), which is what makes smooth edges blend correctly.
    return textureSample(picture, picture_sampler, in.uv);
}
