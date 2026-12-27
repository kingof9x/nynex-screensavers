// Pin screen: a board of square pins, pushed out further where the picture is
// bright, seen by a slowly swaying camera. Each ray walks from pin to pin.
// uK: pin size, height, camera sway, edge light
void look(){vec2 p=(FC-.5*uRes)/uSc;float E=uB.y;float ar=uRes.x/uRes.y;
 float C=uK.x/54.;float Hm=(.03+.1*E+.04*uA.w)*uK.y;int steps=min(80,int(8.+18.*max(1.,uK.y)/uK.x));
 vec3 ro=vec3(.22*sin(uT*.11)*uK.z,.14*cos(uT*.09)*uK.z,-1.45),ta=vec3(0.);vec3 f=normalize(ta-ro),r=normalize(cross(vec3(0.,1.,0.),f)),u=cross(f,r);
 vec3 rd=normalize(f*1.3+r*p.x+u*p.y);
 float t=(-Hm-ro.z)/rd.z;vec3 q=ro+rd*t;vec3 col=vec3(0.);bool hit=false;
 vec2 cell=floor(q.xy/C);vec2 sg=vec2(rd.x<0.?-1.:1.,rd.y<0.?-1.:1.);vec2 inv=1./(abs(rd.xy)+1e-6);
 // (a screen narrower than 1.2:1 measures by its width, so the board does too)
 vec2 board=vec2(uRes/uSc);
 // (where the sway looks past the picture's edge, the picture is mirrored)
 for(int i=0;i<80+LZ;i++){if(i>=steps)break;
  vec2 cu=(cell+.5)*C/board*.9+.5;cu=1.-abs(1.-abs(cu));vec3 c=src(cu);float h=Hm*(.08+.92*lum(c));
  vec2 nb=(cell+.5+.5*sg)*C;vec2 tt=(nb-q.xy)*sg*inv;float tx=max(0.,min(tt.x,tt.y));float zex=q.z+rd.z*tx;
  if(q.z>=-h){vec2 fr=fract(q.xy/C);float side=abs(fr.x-.5)>abs(fr.y-.5)?.62:.42;
   col=c*side*(.5+.5*sat((-q.z)/Hm+.2));hit=true;break;}
  if(zex>=-h){float th=(-h-q.z)/rd.z;vec2 tp=q.xy+rd.xy*th;vec2 fr=fract(tp/C);float edge=min(min(fr.x,1.-fr.x),min(fr.y,1.-fr.y));
   col=c*(1.05+.25*h/Hm)*smoothstep(0.,.1,edge)+vec3(.12)*smoothstep(.12,.0,edge)*(.4+uA.x*.6)*uK.w;hit=true;break;}
  q+=rd*(tx+1e-4);cell=floor(q.xy/C);if(q.z>0.)break;}
 if(!hit)col=vec3(.01);
 col*=1.-dot(p,p)*.15;o=vec4(col,1.);}
