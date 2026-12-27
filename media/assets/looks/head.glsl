#version 450
// Shared by every look: the numbers the program sends each frame, then some helpers.
// The looks were written for the web (WebGL), where y counts up from the bottom of
// the screen, so FC (this pixel's position) is turned round to match.
layout(set = 0, binding = 0, std140) uniform U {
    vec2 uRes;   // size of the picture being drawn, in pixels
    vec2 uPad;
    vec4 uA;     // hits, each falling away: kick, hi-hat, clap, bass
    vec4 uB;     // loudness, energy (how lively the picture is), unused, unused
    vec4 uSrcK;  // which part of the user's picture fills the screen
    vec4 uK;     // this look's own four sliders
    float uT;    // seconds
    float uBar;  // bars of music (one every two seconds)
    float uReset;// 1 = the simulation starts again
    float uFade; // how solid this picture is, for crossfades
    float uSc;   // the size distances are measured in, about the screen's height
    float uFlip; // 1 when drawing to the screen, 0 when drawing into a simulation
    float uLin;  // 1 when the screen wants linear colours
    int LZ;      // always 0; keeps Direct3D from unrolling loops into a huge shader
};
layout(set = 0, binding = 1) uniform sampler smp;
layout(set = 0, binding = 2) uniform texture2D uSpec_t;
layout(set = 0, binding = 3) uniform texture2D uSim_t;
layout(set = 0, binding = 4) uniform texture2D uSrc_t;
layout(location = 0) out vec4 o;
#define uSpec sampler2D(uSpec_t, smp)
#define uSim sampler2D(uSim_t, smp)
#define uSrc sampler2D(uSrc_t, smp)
#define FC vec2(gl_FragCoord.x, uFlip > 0.5 ? uRes.y - gl_FragCoord.y : gl_FragCoord.y)
#define sat(x) clamp(x, 0., 1.)
vec2 vUv;
float h21(vec2 p){vec3 p3=fract(vec3(p.xyx)*.1031);p3+=dot(p3,p3.yzx+33.33);return fract((p3.x+p3.y)*p3.z);}
vec2 h22(vec2 p){vec3 p3=fract(vec3(p.xyx)*vec3(.1031,.1030,.0973));p3+=dot(p3,p3.yzx+33.33);return fract((p3.xx+p3.yz)*p3.zy);}
float vn(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h21(i),h21(i+vec2(1,0)),f.x),mix(h21(i+vec2(0,1)),h21(i+vec2(1,1)),f.x),f.y);}
float fbm(vec2 p){float a=.5,s=0.;for(int i=0;i<5+LZ;i++){s+=a*vn(p);p=p*2.03+vec2(17.1,3.7);a*=.5;}return s;}
vec2 curl(vec2 p){float e=.02;return vec2(fbm(p+vec2(0,e))-fbm(p-vec2(0,e)),-(fbm(p+vec2(e,0))-fbm(p-vec2(e,0))))/(2.*e);}
vec3 hue(float t){return .5+.5*cos(6.28318*(t+vec3(0.,.33,.67)));}
float lum(vec3 c){return dot(c,vec3(.299,.587,.114));}
// Screen position (0..1) to a position in the user's picture.
vec2 cov(vec2 u){return uSrcK.xy+u*uSrcK.zw;}
vec3 src(vec2 u){return textureLod(uSrc,cov(u),0.).rgb;}
vec3 srcAt(vec2 c){return textureLod(uSrc,c,0.).rgb;}
vec4 sim(vec2 u){return textureLod(uSim,u,0.);}
float spec(float f){return textureLod(uSpec,vec2(f,.5),0.).r;}
