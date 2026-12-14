#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f32,pub f32,pub f32,pub f32);
impl Color { pub fn rgb(x:u32)->Self {Self(((x>>16)&255) as f32/255.,((x>>8)&255) as f32/255.,(x&255) as f32/255.,1.)} }
#[derive(Clone,Copy,Debug,PartialEq)] pub enum ThemeMode{System,Light,Dark}
#[derive(Clone,Copy,Debug,PartialEq)] pub enum SeedAccent{MochiTeal,MochiJade,OceanBlue,IrisViolet,CoralWarm}
#[derive(Clone,Copy,Debug)] pub struct LerpScheme{pub is_dark:bool,pub pie:[Color;3],pub primary:Color,pub switch_checked_track:Color,pub primary_container:Color,pub on_primary_container:Color,pub background:Color,pub container:Color,pub surface_elevated:Color,pub on_primary:Color,pub switch_unchecked_track:Color,pub segmented_track:Color,pub on_surface:Color,pub on_surface_variant:Color,pub control_track:Color,pub row_highlight:Color,pub divider:Color,pub outline:Color,pub error:Color}
pub fn build_scheme(seed:SeedAccent,dark:bool)->LerpScheme{
let p=[[ 0x196170, 0x196170, 0xCDE7EE, 0x073742,
          0x7AD0E2, 0x1E788A, 0x194B56, 0xC2EEF8,
          0xEEF2F5, 0x0B1013, 0x161E22,
          0x7BC3D1, 0xB5DCE4, 0xD6EEF3 ],[ 0x1E6A58, 0x1E6A58, 0xCBEBE1, 0x08382D,
          0x7ED6BF, 0x1F7A64, 0x1A4E42, 0xBDF2E3,
          0xEEF3F1, 0x0B110F, 0x151E1C,
          0x86C7B5, 0xB7DFD4, 0xD7F2EA ],[ 0x265CA6, 0x265CA6, 0xD6E3FF, 0x082E66,
          0x9ECAFF, 0x2B66B5, 0x1E457A, 0xD6E3FF,
          0xEEF2F8, 0x0B0F15, 0x151B24,
          0x94B5E8, 0xC2D6F5, 0xE0ECFF ],[ 0x604E9E, 0x604E9E, 0xE7DEFF, 0x23135C,
          0xCABEFF, 0x6D59B3, 0x473780, 0xECE4FF,
          0xF2F0F7, 0x0F0D15, 0x1A1723,
          0xB5A6E6, 0xD4CAFA, 0xECE6FF ],[ 0x9E4231, 0x9E4231, 0xFFDBD3, 0x3E0B03,
          0xFFB4A4, 0xB34B37, 0x782C1D, 0xFFE2DC,
          0xF6F0EE, 0x130D0C, 0x201715,
          0xE89B8E, 0xF5C6BE, 0xFFE3DE ]][seed as usize];
let rgb=|a,b|Color::rgb(if dark{b}else{a});
let alpha=|a,b|{let mut c=rgb(0x161d20,0xe8eff2);c.3=if dark{b}else{a};c};
LerpScheme{is_dark:dark,pie:[p[11],p[12],p[13]].map(Color::rgb),primary:rgb(p[0],p[4]),switch_checked_track:rgb(p[1],p[5]),primary_container:rgb(p[2],p[6]),on_primary_container:rgb(p[3],p[7]),background:rgb(p[8],p[9]),container:rgb(0xffffff,p[10]),surface_elevated:rgb(0xffffff,0x3a464c),on_primary:rgb(0xffffff,0x062930),switch_unchecked_track:rgb(0xdce1e5,0x323b40),segmented_track:rgb(0xd7dce0,0x232b30),on_surface:rgb(0x161d20,0xe8eff2),on_surface_variant:rgb(0x5f6b70,0x8f9ea5),control_track:alpha(0.09,0.12),row_highlight:alpha(0.048,0.06),divider:alpha(0.075,0.08),outline:alpha(0.12,0.14),error:rgb(0xc62828,0xff6b6b)}}
pub fn lerp_scheme(a:LerpScheme,b:LerpScheme,t:f32)->LerpScheme{if t<=0.{return a}if t>=1.{return b}
let m=|x:Color,y:Color|Color(x.0+(y.0-x.0)*t,x.1+(y.1-x.1)*t,x.2+(y.2-x.2)*t,x.3+(y.3-x.3)*t);LerpScheme{is_dark:if t<0.5{a.is_dark}else{b.is_dark},pie:std::array::from_fn(|i|m(a.pie[i],b.pie[i])),primary:m(a.primary,b.primary),switch_checked_track:m(a.switch_checked_track,b.switch_checked_track),primary_container:m(a.primary_container,b.primary_container),on_primary_container:m(a.on_primary_container,b.on_primary_container),background:m(a.background,b.background),container:m(a.container,b.container),surface_elevated:m(a.surface_elevated,b.surface_elevated),on_primary:m(a.on_primary,b.on_primary),switch_unchecked_track:m(a.switch_unchecked_track,b.switch_unchecked_track),segmented_track:m(a.segmented_track,b.segmented_track),on_surface:m(a.on_surface,b.on_surface),on_surface_variant:m(a.on_surface_variant,b.on_surface_variant),control_track:m(a.control_track,b.control_track),row_highlight:m(a.row_highlight,b.row_highlight),divider:m(a.divider,b.divider),outline:m(a.outline,b.outline),error:m(a.error,b.error)}}
#[derive(Clone,Copy,Debug)] pub struct MochiSpring{pub value:f32,pub velocity:f32,pub target:f32}
impl MochiSpring {pub fn new(v:f32)->Self{Self{value:v,velocity:0.,target:v}} pub fn step(&mut self,dt:f32){let dt=dt.min(1.);let n=(dt.max(0.)*240.).ceil().max(1.) as usize;let h=dt.max(0.)/n as f32;for _ in 0..n{self.velocity+=(self.target-self.value)*180.*h;self.velocity*=(-22.*h).exp();self.value+=self.velocity*h;}}}
pub fn rubber_band(x:f32,dimension:f32,limit:f32)->f32{if dimension<=0.||limit<=0.{return 0.}x.signum()*limit*(1.-1./(1.+x.abs()*0.55/limit))}
pub fn jelly_stretch(x:f32)->f32{((x*0.08).tanh()*0.096).clamp(-0.1,0.16)}
pub fn jelly_cross_scale(x:f32)->f32{1./(1.+x).max(0.5).sqrt()}
pub fn concentric_inner(r:f32,t:f32)->f32{(r-t).max(0.)}
