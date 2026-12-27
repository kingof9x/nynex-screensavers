// Ridge lines: the picture as rows of lines that rise where it is bright, each
// hiding the ones behind it.
// uK: number of lines, height, thickness, colour
void look(){vec2 p=(FC-.5*uRes)/uSc;float E=uB.y;float N=floor(64.*uK.x);
 float amp=(.012+.05*E+.02*uA.w)*uK.y;float w=1.4/uRes.y*max(1.,uRes.y/1080.)*uK.z;vec3 col=vec3(.012,.012,.02);
 float k0=floor(vUv.y*N);
 int lo=-1-int(ceil(amp*.15*N)),hi=min(40,1+int(ceil((amp*.85+.006)*N)));
 for(int j=lo;j<=hi;j++){float k=k0-float(j);if(k<0.||k>=N)continue;float base=(k+.5)/N;
  vec3 c=src(vec2(vUv.x,base));float l=lum(c);
  float y=base+amp*(l-.15)+spec(abs(vUv.x-.5)*1.6)*.006*uA.x;float d=vUv.y-y;
  if(d<0.)col=vec3(.012,.012,.02)+c*.1*smoothstep(-.06,0.,d);
  col=mix(col,mix(vec3(.9),c*1.5+.1,sat(.75*uK.w))*(.55+.6*l+uA.x*.15),smoothstep(w*1.6,w*.4,abs(d)));}
 col*=1.-dot(p,p)*.15;o=vec4(col,1.);}
