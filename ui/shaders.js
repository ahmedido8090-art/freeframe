// Built-in wallpaper scenes, all drawn by the GPU from a few lines of maths.
// Used by the wallpaper window and by the previews in the settings.
"use strict";

const HEAD = `precision mediump float;
uniform vec2 R; uniform float T, I, BASS, MID, HIGH; uniform vec2 M; uniform vec3 CLICK;
uniform vec3 A, B, K; uniform float S[32];
#define PI 3.14159265
float hash(vec2 p){ p = fract(p*vec2(123.34, 456.21)); p += dot(p, p+45.32); return fract(p.x*p.y); }
float noise(vec2 p){ vec2 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x), mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x), f.y); }
float fbm(vec2 p){ float v=0., a=.5; for(int i=0;i<5;i++){ v+=a*noise(p); p=p*2.02+vec2(1.7,9.2); a*=.5; } return v; }
float spec(float x){ int n=int(clamp(x,0.,.999)*32.); for(int i=0;i<32;i++) if(i==n) return S[i]; return 0.; }
float dots(vec2 p, float scale, float size){ vec2 g=floor(p*scale), f=fract(p*scale)-.5;
  vec2 o=vec2(hash(g), hash(g+7.3))-.5; return smoothstep(size, 0., length(f-o*.7)); }
`;

// uv: 0..1 across the screen. p: centred, height = 1.
const TAIL = `
void main(){
  vec2 uv = gl_FragCoord.xy/R; vec2 p = (gl_FragCoord.xy - .5*R)/R.y;
  vec3 c = scene(uv, p);
  vec2 m = (vec2(M.x, 1.-M.y) - .5) * vec2(R.x/R.y, 1.);
  if (M.x >= 0.) c += A * .12 * exp(-7.*length(p-m));
  if (CLICK.z < 2.) { vec2 q=(vec2(CLICK.x,1.-CLICK.y)-.5)*vec2(R.x/R.y,1.);
    c += B * exp(-60.*abs(length(p-q)-CLICK.z*.6)) * (1.-CLICK.z*.5); }
  gl_FragColor = vec4(c, 1.);
}`;

const SCENES = {
  aurora: ["Aurora", `vec3 scene(vec2 uv, vec2 p){ vec3 c=K;
    for(int i=0;i<4;i++){ float f=float(i); float y=.55+.09*f+.22*(fbm(vec2(p.x*1.4+f*3., T*.12+f))-.5)-.15;
      float d=uv.y-y; float band=exp(-abs(d)*(d>0.?6.:28.)); float rays=.6+.4*noise(vec2(p.x*22.+f*9., T*.6));
      c+=mix(A,B,f/3.)*band*rays*(.25+.5*I+BASS*.5); }
    c+=dots(p,38.,.06)*.6*uv.y; return c; }`],
  synthwave: ["Synthwave", `vec3 scene(vec2 uv, vec2 p){ float h=-.05; vec3 c=mix(K, B*.35, smoothstep(.5,h,p.y));
    vec2 s=p-vec2(0.,.14); float sun=smoothstep(.245,.24,length(s))*step(.012+.012*(.14-s.y)*8., mod(s.y-T*.02,.04)+step(0.,s.y));
    c=mix(c, mix(A, vec3(1.,.8,.4), clamp(s.y*3.+.4,0.,1.)), sun); c+=A*.25*exp(-6.*abs(length(s)-.24))*(I+BASS);
    float mt=h+.11*fbm(vec2(p.x*3.,2.))*smoothstep(.15,.6,abs(p.x)); if(p.y<mt && p.y>h) c=K*.6+B*.08*exp(-40.*(mt-p.y));
    if(p.y<h){ float z=.12/(h-p.y); vec2 g=vec2(p.x*z, z+T*.6);
      float l=max(smoothstep(.06*z,0.,abs(fract(g.x*3.)-.5)-.0)*1., 0.);
      l=max(1.-smoothstep(0.,.03*z+.02,abs(fract(g.x*4.+.5)-.5)), 1.-smoothstep(0.,.05*z+.02,abs(fract(g.y*2.)-.5)));
      c=K*.5+A*l*(.5+I*.6+BASS)*exp(-z*.18); }
    c+=A*.6*exp(-90.*abs(p.y-h)); return c; }`],
  starfield: ["Warp stars", `vec3 scene(vec2 uv, vec2 p){ vec3 c=K*.6; float a=atan(p.y,p.x), r=length(p);
    for(int i=0;i<4;i++){ float f=float(i); vec2 g=vec2(a*40./PI+f*13., .35/(r+.02)+T*(1.2+f*.5)+BASS);
      vec2 id=floor(g), q=fract(g)-.5; float n=hash(id+f*31.);
      if(n>1.-.12*(.4+I)) c+=mix(A,vec3(1.),n*n)*smoothstep(.5,0.,abs(q.x)*2.)*smoothstep(.5,0.,abs(q.y))*smoothstep(0.,.5,r); }
    return c+B*.15*exp(-5.*r); }`],
  nebula: ["Nebula", `vec3 scene(vec2 uv, vec2 p){ vec2 q=vec2(fbm(p*1.8+T*.03), fbm(p*1.8+vec2(5.2,1.3)-T*.02));
    float n=fbm(p*2.+q*2.2); vec3 c=mix(K, A, smoothstep(.35,.85,n)*(.4+I*.7)); c=mix(c, B, smoothstep(.45,.9,q.x*n*1.8)*(.7+BASS));
    c+=dots(p+q*.02,30.,.07)*(.6+.4*sin(T*2.+p.x*40.))+dots(p,70.,.08)*.35; return c; }`],
  plasma: ["Plasma", `vec3 scene(vec2 uv, vec2 p){ float t=T*.4;
    float v=sin(p.x*5.+t)+sin(p.y*6.-t*1.3)+sin((p.x+p.y)*4.+t*.7)+sin(length(p+.3*vec2(sin(t),cos(t*.8)))*11.-t*2.);
    v=v*.25+BASS*.3; vec3 c=mix(K,A,.5+.5*sin(v*PI)); return mix(c,B,(.5+.5*cos(v*PI*1.5))*I); }`],
  ocean: ["Deep waves", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(K, B*.3, uv.y);
    for(int i=0;i<7;i++){ float f=float(i); float y=.62-f*.085+.035*sin(p.x*(3.+f*.6)+T*(.4+f*.12)+f*1.7)
        +.03*(fbm(vec2(p.x*2.+T*.08*(f+1.),f))-.5)+spec(abs(fract(uv.x+f*.13)-.5)*2.)*.05;
      if(uv.y<y){ c=mix(B,K,f/7.)*(.45+.35*f/7.); c+=A*exp(-90.*(y-uv.y))*(.3+I*.7); } }
    return c+A*.3*exp(-18.*length(p-vec2(.45,.32))); }`],
  lava: ["Lava lamp", `vec3 scene(vec2 uv, vec2 p){ float f=0.;
    for(int i=0;i<9;i++){ float n=float(i); vec2 c=vec2(sin(T*(.11+.02*n)+n*2.4)*.7, sin(T*(.17+.015*n)+n*1.3)*.48);
      float r=.075+.04*hash(vec2(n,1.))+BASS*.03; f+=r*r/(dot(p-c,p-c)+.001); }
    float body=smoothstep(.9,1.05,f); vec3 c=K+A*f*.12*I; return mix(c, mix(A,B,clamp(uv.y+.25*sin(f*2.),0.,1.)), body); }`],
  matrix: ["Code rain", `vec3 scene(vec2 uv, vec2 p){ vec2 cell=vec2(R.y/45.*.6, R.y/45.); vec2 g=floor(gl_FragCoord.xy/cell), q=fract(gl_FragCoord.xy/cell);
    float n=hash(vec2(g.x,3.)); float head=fract(T*(.08+.14*n)+n*7.)*75.; float d=g.y-(45.-head);
    float trail=d>=0.?exp(-d*(.3-.2*I)):0.; vec2 b=floor(q*vec2(4.,6.));
    float glyph=step(.52,hash(b+g*7.+floor(T*(1.+3.*hash(g))+hash(g)*9.)))*step(.1,q.x)*step(q.x,.9)*step(.12,q.y)*step(q.y,.9);
    return K*.4+mix(A,vec3(1.),step(d,.9)*step(0.,d))*glyph*trail*(1.+HIGH); }`],
  rain: ["Neon rain", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(K*1.3, K*.4, uv.y);
    c+=A*.22*exp(-5.*length(p-vec2(-.5,-.25)))+B*.22*exp(-5.*length(p-vec2(.55,-.1)));
    for(int i=0;i<4;i++){ float f=float(i); float s=30.+f*22.; vec2 q=vec2((p.x+p.y*.12)*s, p.y*(2.+f)+T*(2.6-f*.3));
      vec2 id=floor(q), k=fract(q); if(hash(id+f)>1.-.35*(.3+I)) c+=mix(B,vec3(.8),.4)*smoothstep(.12,0.,abs(k.x-.5))*k.y*(.45-f*.08); }
    return c; }`],
  snow: ["Snowfall", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(B*.28, K, uv.y);
    for(int i=0;i<6;i++){ float f=float(i); float s=6.+f*4.; vec2 q=p+vec2(.06*sin(T*.5+p.y*4.+f)+T*.01*f, T*(.11-f*.012));
      c+=vec3(dots(q+f*3.7, s, .11-f*.008))*(.9-f*.12)*(.3+I); }
    float hill=.16+.06*fbm(vec2(p.x*2.2,1.)); if(uv.y<hill) c=mix(c, mix(A,vec3(1.),.6)*(.35+uv.y*2.), .85); return c; }`],
  sakura: ["Sakura petals", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(K, B*.4, 1.-uv.y); c+=vec3(1.,.95,.9)*smoothstep(.13,.125,length(p-vec2(.5,.24)))*.8;
    for(int i=0;i<36;i++){ float f=float(i); float n=hash(vec2(f,2.)), s=.012+.018*hash(vec2(f,5.));
      vec2 pos=vec2(fract(hash(vec2(f,9.))+T*.02*(.5+n)+.03*sin(T+f))*2.4-1.2, .6-fract(n+T*.05*(.6+n))*1.2);
      vec2 d=p-pos; float a=T*(.5+n)+f; d=mat2(cos(a),-sin(a),sin(a),cos(a))*d; d.y*=1.8+.6*sin(T*1.5+f);
      float petal=smoothstep(s, s*.7, length(d))*(1.-smoothstep(s*.2,0.,length(d-vec2(s,0.)))); c=mix(c, mix(A,vec3(1.),n*.5), petal*(.5+I*.5)); }
    return c; }`],
  fireflies: ["Fireflies", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(K, B*.14, uv.y);
    for(int i=0;i<34;i++){ float f=float(i); vec2 pos=vec2((hash(vec2(f,1.))-.5)*1.9, (hash(vec2(f,2.))-.6)*.85);
      pos+=vec2(sin(T*.3+f*2.), cos(T*.23+f*5.))*.09; float blink=pow(.5+.5*sin(T*(.8+hash(vec2(f,3.)))+f*7.),3.);
      float d=length(p-pos); c+=A*(.0016/(d*d+.0012))*.35*blink*(.4+I+MID); }
    for(int i=0;i<2;i++){ float f=float(i); float g=.12+f*.05+.09*noise(vec2(p.x*(18.-f*6.)+sin(T*.4)*.3,f))-f*.09; if(uv.y<g) c=K*(.5-f*.3); }
    return c; }`],
  galaxy: ["Spiral galaxy", `vec3 scene(vec2 uv, vec2 p){ vec2 q=p*vec2(1.,1.7); float r=length(q), a=atan(q.y,q.x);
    float arm=.5+.5*cos(a*2.-log(r+.02)*7.+T*.35); float dust=fbm(vec2(a*3.+r*8.-T*.1, r*14.));
    vec3 c=K+mix(A,B,clamp(r*1.6,0.,1.))*pow(arm,3.)*dust*exp(-r*2.4)*(1.6+I*2.+BASS*2.);
    c+=mix(vec3(1.),A,.3)*exp(-r*14.)*(1.+BASS); float ang=T*.05; vec2 s=mat2(cos(ang),-sin(ang),sin(ang),cos(ang))*p;
    return c+dots(s,32.,.07)*.55+dots(s,75.,.09)*.3; }`],
  hexpulse: ["Hex pulse", `vec3 scene(vec2 uv, vec2 p){ vec2 q=p*11., r=vec2(1.,1.732), h=r*.5;
    vec2 a=mod(q,r)-h, b=mod(q-h,r)-h; vec2 g=dot(a,a)<dot(b,b)?a:b; vec2 id=q-g;
    float d=max(abs(g.x), dot(abs(g), normalize(r))); float w=.5+.5*sin(length(id)*.7-T*2.+hash(floor(id*2.))*2.);
    float on=pow(w,6.)*(.4+I)+spec(length(id)/13.)*.8;
    return K+mix(A,B,uv.x)*(smoothstep(.43,.47,d)*(.12+on*.8)+on*.22*step(d,.43)); }`],
  ripples: ["Ripples", `vec3 scene(vec2 uv, vec2 p){ float h=0.;
    for(int i=0;i<5;i++){ float f=float(i); vec2 c=vec2(sin(f*4.1+T*.07)*.7, cos(f*2.7+T*.05)*.4);
      float d=length(p-c); h+=sin(d*(38.+f*3.)-T*(2.+f*.3))*exp(-d*2.2); }
    h*=.35+BASS*.4; return K+mix(B,A,.5+h)*pow(abs(h),1.3)*(.5+I)+B*.08; }`],
  topo: ["Contour lines", `vec3 scene(vec2 uv, vec2 p){ float n=fbm(p*1.9+vec2(T*.025, sin(T*.04)))*13.+BASS;
    float line=1.-smoothstep(0.,.09,abs(fract(n)-.5)-.0); float major=step(mod(floor(n),4.),.5);
    return K+mix(B,A,major)*line*(.25+I*.5+major*.3); }`],
  cells: ["Living cells", `vec3 scene(vec2 uv, vec2 p){ vec2 q=p*5.; vec2 i=floor(q), f=fract(q); float d1=8., d2=8., id=0.;
    for(int y=-1;y<=1;y++) for(int x=-1;x<=1;x++){ vec2 g=vec2(x,y); vec2 o=vec2(hash(i+g),hash(i+g+17.));
      o=.5+.4*sin(T*.6+6.28*o); float d=length(g+o-f); if(d<d1){ d2=d1; d1=d; id=hash(i+g+5.); } else if(d<d2) d2=d; }
    float edge=1.-smoothstep(0.,.09,d2-d1); return K+mix(A,B,id)*(edge*(.45+I*.7+BASS)+(1.-d1)*.14); }`],
  city: ["Night city", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(B*.35, K, smoothstep(.0,.8,uv.y)); c+=dots(p,34.,.05)*.6*step(.55,uv.y);
    c+=mix(A,vec3(1.),.7)*smoothstep(.075,.07,length(p-vec2(-.55,.28)));
    for(int i=0;i<3;i++){ float f=float(i); float w=.075+f*.02; float x=p.x+T*.008*(f+1.)+f*5.; float id=floor(x/w);
      float h=.2-f*.05+.3*hash(vec2(id,f))*(1.-f*.22)+spec(hash(vec2(id,8.)))*.04;
      if(uv.y<h && fract(x/w)>.06){ c=K*(.85-f*.3); vec2 win=vec2(fract(x/w)*4., uv.y*55.);
        float lit=step(.72-I*.2, hash(floor(win)+id*13.+floor(T*.06+hash(floor(win))*4.)));
        c+=mix(A,vec3(1.,.85,.55),hash(vec2(id,4.)))*lit*step(.3,fract(win.x))*step(.35,fract(win.y))*(.3+f*.22); } }
    return c; }`],
  mountains: ["Sunset ridges", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(A, mix(B,K,smoothstep(.55,1.,uv.y)), smoothstep(.3,.75,uv.y));
    vec2 sun=vec2(.22, -.02+.09*sin(T*.04)); c+=vec3(1.,.82,.55)*smoothstep(.12,.115,length(p-sun))+A*.35*exp(-5.*length(p-sun));
    for(int i=0;i<5;i++){ float f=float(i); float y=.5-f*.085+.2*(fbm(vec2(p.x*(1.3+f*.25)+f*7.+T*.006*(f+1.), f))-.5);
      if(uv.y<y) c=mix(mix(A,B,.5)*.7, K*.55, f/4.); }
    return c*(.75+.35*I); }`],
  spectrum: ["Audio rings", `vec3 scene(vec2 uv, vec2 p){ float r=length(p), a=abs(atan(p.x,p.y))/PI; float v=spec(a);
    float idle=.012*sin(a*40.+T*2.); float ring=.2+BASS*.04; float bar=step(ring,r)*step(r,ring+.015+v*.22+idle)*step(.25,fract(a*48.));
    vec3 c=K+mix(A,B,a)*bar*(.8+I*.4); c+=A*.35*exp(-55.*abs(r-ring+.012))+B*BASS*.3*exp(-7.*r);
    float base=spec(uv.x)*.22; if(uv.y<base) c+=mix(B,A,uv.y/max(base,.01))*.35*step(.2,fract(uv.x*64.)); return c; }`],
  bokeh: ["Soft bokeh", `vec3 scene(vec2 uv, vec2 p){ vec3 c=mix(K, B*.2, uv.x);
    for(int i=0;i<30;i++){ float f=float(i); float n=hash(vec2(f,4.)); float s=.03+.1*hash(vec2(f,7.));
      vec2 pos=vec2((hash(vec2(f,1.))-.5)*2.+.08*sin(T*.2+f), fract(n+T*.012*(1.+n))*1.4-.7); float d=length(p-pos);
      c+=mix(A,B,n)*smoothstep(s,s*.82,d)*(.1+.14*I+spec(n)*.3)*(.7+.3*sin(T*.7+f)); }
    return c; }`],
  flow: ["Silk flow", `vec3 scene(vec2 uv, vec2 p){ vec2 q=p;
    for(int i=1;i<5;i++){ float f=float(i); q+=vec2(.32/f*sin(f*2.2*q.y+T*.22+f), .32/f*cos(f*1.8*q.x+T*.18)); }
    float v=.5+.5*sin(q.x*3.+q.y*2.); vec3 c=mix(K, B, smoothstep(.1,.75,v)); c=mix(c, A, smoothstep(.6,1.,v+BASS*.2));
    return c*(.6+.5*I)+pow(v,9.)*.25; }`],
  tunnel: ["Neon tunnel", `vec3 scene(vec2 uv, vec2 p){ p+=.07*vec2(sin(T*.3),cos(T*.4)); float r=max(abs(p.x)*.62,abs(p.y))+.001, a=atan(p.y,p.x);
    float z=.28/r+T*.8; float ring=1.-smoothstep(0.,.07+.03/r*.1,abs(fract(z)-.5)); float spoke=1.-smoothstep(0.,.04,abs(fract(a*8./PI)-.5));
    vec3 col=mix(A,B,.5+.5*sin(floor(z)*1.7)); return K+col*(ring*(.5+I*.6+BASS)+spoke*.18)*smoothstep(0.,.3,r); }`],
  circuit: ["Circuit board", `vec3 scene(vec2 uv, vec2 p){ vec2 q=p*13., i=floor(q), f=fract(q)-.5; if(hash(i)>.5) f.x=-f.x;
    float d=min(abs(length(f-.5)-.5), abs(length(f+.5)-.5)); float wire=smoothstep(.075,.04,d);
    float pulse=pow(.5+.5*sin((i.x+i.y)*.8+fbm(i*.3)*9.-T*2.4),10.); float pad=smoothstep(.13,.1,length(f))*step(.82,hash(i+3.));
    return K+B*wire*.22+A*wire*pulse*(.5+I+HIGH)+mix(A,B,.5)*pad*(.3+pulse); }`],
};

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

/** Wraps a canvas in a WebGL renderer. draw(state) paints one frame. */
function makeRenderer(canvas, keep = true) {
  const gl = canvas.getContext("webgl", { alpha: false, antialias: false, depth: false, stencil: false,
    preserveDrawingBuffer: keep, powerPreference: "low-power" });
  if (!gl) return null;
  const vs = "attribute vec2 v; void main(){ gl_Position = vec4(v,0.,1.); }";
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const programs = new Map();
  let lost = false;
  canvas.addEventListener("webglcontextlost", (e) => { e.preventDefault(); lost = true; });
  canvas.addEventListener("webglcontextrestored", () => { lost = false; programs.clear(); location.reload(); });

  function compile(source) {
    const program = gl.createProgram();
    for (const [type, text] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, source]]) {
      const s = gl.createShader(type);
      gl.shaderSource(s, text);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
      gl.attachShader(program, s);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
    return program;
  }
  function get(key, source) {
    if (!programs.has(key)) programs.set(key, compile(source));
    return programs.get(key);
  }
  return {
    gl,
    /** A user's Shadertoy-style file providing mainImage(). */
    custom(text) {
      programs.set("custom", compile(`precision mediump float;
uniform vec2 R; uniform float T; uniform vec2 M;
#define iResolution vec3(R,1.)
#define iTime T
#define iMouse vec4(M.x*R.x, (1.-M.y)*R.y, 0., 0.)
${text}
void main(){ vec4 c = vec4(0.); mainImage(c, gl_FragCoord.xy); gl_FragColor = vec4(c.rgb, 1.); }`));
    },
    draw(s) {
      if (lost) return;
      const program = s.scene === "custom" ? programs.get("custom")
        : get(s.scene, `${HEAD}${(SCENES[s.scene] || SCENES.aurora)[1]}${TAIL}`);
      if (!program) return;
      gl.useProgram(program);
      gl.viewport(0, 0, canvas.width, canvas.height);
      const at = gl.getAttribLocation(program, "v");
      gl.enableVertexAttribArray(at);
      gl.vertexAttribPointer(at, 2, gl.FLOAT, false, 0, 0);
      // looked up once per program, not once per frame
      program.u ??= {};
      const u = (n) => (n in program.u ? program.u[n] : (program.u[n] = gl.getUniformLocation(program, n)));
      const audio = s.audio || [];
      const avg = (from, to) => audio.slice(from, to).reduce((a, b) => a + b, 0) / (to - from) || 0;
      gl.uniform2f(u("R"), canvas.width, canvas.height);
      gl.uniform1f(u("T"), s.time);
      gl.uniform1f(u("I"), s.intensity);
      gl.uniform2f(u("M"), s.x ?? -1, s.y ?? -1);
      gl.uniform3f(u("CLICK"), ...(s.click || [0, 0, 9]));
      gl.uniform3f(u("A"), ...rgb(s.colors[0]));
      gl.uniform3f(u("B"), ...rgb(s.colors[1]));
      gl.uniform3f(u("K"), ...rgb(s.colors[2]));
      gl.uniform1f(u("BASS"), avg(0, 8));
      gl.uniform1f(u("MID"), avg(8, 22));
      gl.uniform1f(u("HIGH"), avg(22, 32));
      const bands = new Float32Array(32);
      bands.set(audio.slice(0, 32));
      gl.uniform1fv(u("S[0]"), bands);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
  };
}
