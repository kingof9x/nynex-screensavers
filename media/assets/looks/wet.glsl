// Wet paint: draws what wetSim.glsl has smeared, lit from one side like thick paint.
// uK: flow, how much it holds the picture, thickness, colour shimmer
void look(){vec2 p=(FC-.5*uRes)/uSc;float E=uB.y;
 vec2 um=(vUv-.5)*(1.-uA.x*.008)+.5;
 vec2 px=1./vec2(textureSize(uSim,0));vec3 c=sim(um).rgb;
 float gx=sim(um+vec2(px.x*3.,0.)).a-sim(um-vec2(px.x*3.,0.)).a,gy=sim(um+vec2(0.,px.y*3.)).a-sim(um-vec2(0.,px.y*3.)).a;
 vec3 n=normalize(vec3(-gx*uK.z,-gy*uK.z,.12));vec3 L=normalize(vec3(cos(uT*.1),sin(uT*.1),.8));
 vec3 col=c*(.72+.5*sat(dot(n,L)))+hue(lum(c)+uBar*.04)*min(.5,length(vec2(gx,gy))*1.2)*E*.35*uK.w;
 col*=1.-dot(p,p)*.12;o=vec4(col,1.);}
