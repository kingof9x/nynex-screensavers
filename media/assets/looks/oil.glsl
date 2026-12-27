// Oil paint: each pixel takes the calmest of four neighbouring patches (a Kuwahara
// filter), which leaves flat dabs of colour; then brush hairs and a canvas weave.
// uK: brush size, brush marks, canvas, colour
void look(){vec2 p=(FC-.5*uRes)/uSc;float E=uB.y;vec2 ts=vec2(textureSize(uSrc,0));vec2 px=1./ts;vec2 at=cov(vUv);
 float r=(1.1+2.6*smoothstep(.1,1.,E)+uA.w*.5)*ts.y*abs(uSrcK.w)/576.*uK.x;vec3 best=vec3(0.);float bv=1e9;
 for(int q=0;q<4+LZ;q++){vec2 sg=vec2(q==0||q==2?-1.:1.,q<2?-1.:1.);vec3 m=vec3(0.),m2=vec3(0.);
  for(int j=0;j<4+LZ;j++)for(int i=0;i<4+LZ;i++){vec3 c=srcAt(at+sg*vec2(float(i),float(j))*r*px);m+=c;m2+=c*c;}
  m/=16.;m2=m2/16.-m*m;float v=m2.r+m2.g+m2.b;if(v<bv){bv=v;best=m;}}
 float e=px.x*r*2.;float lx=lum(srcAt(at+vec2(e,0.)))-lum(srcAt(at-vec2(e,0.))),ly=lum(srcAt(at+vec2(0.,e)))-lum(srcAt(at-vec2(0.,e)));
 vec2 dir=normalize(vec2(-ly,lx)+1e-4);float br=vn(vec2(dot(p,dir)*14.,dot(p,vec2(-dir.y,dir.x))*230.));
 float weave=(sin(FC.x*1.57*1080./uRes.y)*sin(FC.y*1.57*1080./uRes.y))*.025*uK.z;
 vec3 col=best*(1.01+.22*(br-.5)*uK.y)+weave;col=mix(vec3(lum(col)),col,(1.15+uA.x*.25)*uK.w);
 col*=1.-dot(p,p)*.12;o=vec4(col,1.);}
