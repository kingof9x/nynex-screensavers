// As it is: the picture itself, drifting slowly (the program moves uSrcK).
// uK: drift, brightness, colour, zoom on the beat
void look(){vec2 u=(vUv-.5)*(1.-uA.x*.02*uK.w)+.5;vec3 c=src(u)*uK.y;o=vec4(mix(vec3(lum(c)),c,uK.z),1.);}
