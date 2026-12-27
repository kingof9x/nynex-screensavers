// Shards: the picture as broken panes of glass (Voronoi cells) that keep shifting,
// in three sizes: quiet moments show big panes, lively ones break them up.
// uK: shard size, movement, tilt light, edge light
vec4 vor(vec2 x){vec2 n=floor(x),f=fract(x);vec2 mg=vec2(0.),mr=vec2(0.);float md=8.;float T=uT*.12*uK.y;
 for(int j=-1;j<=1+LZ;j++)for(int i=-1;i<=1+LZ;i++){vec2 g=vec2(float(i),float(j));vec2 o2=h22(n+g);o2=.5+.38*sin(T+6.2831*o2);vec2 r=g+o2-f;float d=dot(r,r);if(d<md){md=d;mr=r;mg=g;}}
 float mb=8.;for(int j=-2;j<=2+LZ;j++)for(int i=-2;i<=2+LZ;i++){vec2 g=mg+vec2(float(i),float(j));vec2 o2=h22(n+g);o2=.5+.38*sin(T+6.2831*o2);vec2 r=g+o2-f;if(dot(mr-r,mr-r)>1e-5)mb=min(mb,dot(.5*(mr+r),normalize(r-mr)));}
 return vec4(x+mr,mb,h21(n+mg));}
vec3 pane(vec2 p,float sc){vec4 v=vor(p*sc);vec2 cu=v.xy/sc/(uRes/uSc)+.5;vec3 c=src(clamp(cu,.002,.998));
 vec2 loc=p*sc-v.xy;float tilt=1.+((.36*v.w-.18)+.25*dot(loc,vec2(.6,.8)))*uK.z;
 c*=tilt;c+=vec3(1.)*smoothstep(.7,1.,v.w)*uA.x*.12;c*=smoothstep(0.,.05,v.z);c+=vec3(.8,.9,1.)*smoothstep(.07,.05,v.z)*smoothstep(.03,.05,v.z)*.18*uK.w;return c;}
void look(){vec2 p=(FC-.5*uRes)/uSc;float E=uB.y;
 vec3 a=pane(p,11./uK.x),b=pane(p,28./uK.x),c=pane(p,64./uK.x);
 float m1=smoothstep(.2,.5,E+(fbm(p*1.5+uT*.03)-.5)*.3),m2=smoothstep(.6,.95,E+(fbm(p*2.+7.-uT*.03)-.5)*.3);
 vec3 col=mix(mix(a,b,m1),c,m2);col*=1.-dot(p,p)*.14;o=vec4(col,1.);}
