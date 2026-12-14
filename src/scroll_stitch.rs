use crate::capture::CapturedImage;
pub struct ScrollStitcher{pub image:Option<CapturedImage>,pub max_height:u32}
impl Default for ScrollStitcher{fn default()->Self{Self{image:None,max_height:30000}}}
fn features(data:&[u8],stride:usize)->Vec<Vec<u8>>{data.chunks_exact(stride).map(|row|row.chunks(4*(stride/4).div_ceil(64)).flat_map(|chunk|std::array::from_fn::<_,3,_>(|k|(chunk.iter().skip(k).step_by(4).map(|&x|x as u64).sum::<u64>()/(chunk.len()/4)as u64)as u8)).collect()).collect()}
impl ScrollStitcher{pub fn push(&mut self,frame:CapturedImage)->Option<&CapturedImage>{
if !frame.valid()||frame.height>self.max_height{return self.image.as_ref()}
if let Some(out)=&mut self.image{if out.width==frame.width{
let stride=frame.width as usize*4;let h=out.height.min(frame.height)as usize;
let a=features(&out.bgra[out.bgra.len()-h*stride..],stride);let b=features(&frame.bgra,stride);
let mut best=0;let mut score=0.045;
for n in ((h/16).clamp(1,24)..=h).rev(){
let step=(n/48).max(1);
let mut sad=0u64;let count=n.div_ceil(step)*a[0].len();
for i in (0..n).step_by(step){sad+=a[h-n+i].iter().zip(&b[i]).map(|(x,y)|x.abs_diff(*y)as u64).sum::<u64>();if sad as f64>score*255.*count as f64{break}}
let error=sad as f64/(255.*count as f64);if error<score{best=n;score=error;if sad==0{break}}}
let add=frame.height-best as u32;if best>0&&add<=self.max_height.saturating_sub(out.height){out.bgra.extend_from_slice(&frame.bgra[best*stride..]);out.height+=add}
}}else{self.image=Some(frame)}self.image.as_ref()}}
pub fn send_scroll_wheel_down()->std::io::Result<()>{use windows::Win32::UI::Input::KeyboardAndMouse::*;
let input=INPUT{r#type:INPUT_MOUSE,Anonymous:INPUT_0{mi:MOUSEINPUT{mouseData:(-120i32)as u32,dwFlags:MOUSEEVENTF_WHEEL,..Default::default()}}};
if unsafe{SendInput(&[input],size_of::<INPUT>()as i32)}==1{Ok(())}else{Err(std::io::Error::last_os_error())}}
