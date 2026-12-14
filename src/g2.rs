#[derive(Clone,Copy,Debug)] pub struct Rect{pub left:f32,pub top:f32,pub right:f32,pub bottom:f32}
pub fn supercircle_sdf(x:f32,y:f32,rx:f32,ry:f32,n:f32)->f32 {let rx=rx.abs().max(f32::EPSILON);let ry=ry.abs().max(f32::EPSILON);let n=n.clamp(1.,8.);let a=(x.abs()/rx).powf(n);let b=(y.abs()/ry).powf(n);((a+b).powf(1./n)-1.)*rx.min(ry)}

use windows::{core::Result,Win32::Graphics::Direct2D::{*,Common::*}};
pub fn create_g2_round_rect(f:&ID2D1Factory,r:Rect,radius:f32)->Result<ID2D1PathGeometry>{create_g2_round_rect4(f,r,[radius;4])}
// Clockwise from top left. Collinear controls give zero curvature at
// straight edges. Mirror symmetry matches curvature at the diagonal.
pub fn create_g2_round_rect4(f:&ID2D1Factory,r:Rect,radii:[f32;4])->Result<ID2D1PathGeometry>{unsafe{
let path=f.CreatePathGeometry()?;let s=path.Open()?;
let [tl,tr,br,bl]=radii.map(|x|x.max(0.).min(((r.right-r.left).min(r.bottom-r.top)*0.5).max(0.)));
s.BeginFigure(D2D_POINT_2F{x:r.left+tl,y:r.top},D2D1_FIGURE_BEGIN_FILLED);
for (x,y,u,v,d) in [(r.right,r.top,1.,0.,tr),(r.right,r.bottom,0.,1.,br),(r.left,r.bottom,-1.,0.,bl),(r.left,r.top,0.,-1.,tl)]{
let p=|a:f32,b:f32|D2D_POINT_2F{x:x-d*(a*u+b*v),y:y+d*(b*u-a*v)};
s.AddLine(p(1.,0.));if d>0.{
s.AddBezier(&D2D1_BEZIER_SEGMENT{point1:p(0.68,0.),point2:p(0.36,0.),point3:p(0.18,0.18)});
s.AddBezier(&D2D1_BEZIER_SEGMENT{point1:p(0.,0.36),point2:p(0.,0.68),point3:p(0.,1.)});}}
s.EndFigure(D2D1_FIGURE_END_CLOSED);s.Close()?;Ok(path)}}
pub fn fill_g2_round_rect(dc:&ID2D1RenderTarget,r:Rect,d:f32,color:D2D1_COLOR_F)->Result<()>{unsafe{let path=create_g2_round_rect(&dc.GetFactory()?,r,d)?;let brush=dc.CreateSolidColorBrush(&color,None)?;dc.FillGeometry(&path,&brush,None);Ok(())}}
pub fn stroke_g2_round_rect(dc:&ID2D1RenderTarget,r:Rect,d:f32,width:f32,color:D2D1_COLOR_F)->Result<()>{unsafe{let path=create_g2_round_rect(&dc.GetFactory()?,r,d)?;let brush=dc.CreateSolidColorBrush(&color,None)?;dc.DrawGeometry(&path,&brush,width,None);Ok(())}}
pub fn draw_thumb_contact_shadow(dc:&ID2D1RenderTarget,r:Rect)->Result<()>{for i in 0..6{let d=i as f32*0.6;fill_g2_round_rect(dc,Rect{left:r.left-d,right:r.right+d,top:r.top+2.-d,bottom:r.bottom+2.+d},(r.bottom-r.top)*0.5+d,D2D1_COLOR_F{a:0.055-d*0.014,..Default::default()})?}Ok(())}

