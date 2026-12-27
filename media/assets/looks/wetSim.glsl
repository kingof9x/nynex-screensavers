// Wet paint's simulation, 60 steps a second: each step drags the paint along the
// picture's own edges, then lets a little of the picture back in. rgb = paint, a = thickness.
void look(){vec2 px=1./vec2(textureSize(uSim,0));vec2 ar=vec2(uRes.x/uRes.y,1.);vec3 s=src(vUv);
 if(uReset>.5){o=vec4(s,lum(s));return;}
 vec2 e=px*5.;float lx=lum(src(vUv+vec2(e.x,0.)))-lum(src(vUv-vec2(e.x,0.))),ly=lum(src(vUv+vec2(0.,e.y)))-lum(src(vUv-vec2(0.,e.y)));
 vec2 gr=vec2(lx,ly);vec2 p=(vUv-.5)*ar;float E=uB.y;
 vec2 v=(vec2(-gr.y,gr.x)*2.5*(.2+E)+curl(p*1.5+uT*.03)*.07*E)*uK.x;v=clamp(v,-1.,1.);
 vec4 pv=sim(vUv-v*.005/ar);float hold=clamp(mix(.3,.03,smoothstep(.15,.95,E))*uK.y,.002,1.);
 vec3 c=clamp(mix(pv.rgb,s,hold),0.,1.);o=vec4(c,mix(pv.a,lum(c),.15));}
