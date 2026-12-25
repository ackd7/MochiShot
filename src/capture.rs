#[derive(Clone,Debug)] pub struct CapturedImage{pub width:u32,pub height:u32,pub bgra:Vec<u8>}
impl CapturedImage{pub fn new(width:u32,height:u32,bgra:Vec<u8>)->Self{Self{width,height,bgra}} pub fn mosaic(&mut self,block:u32){if !self.valid(){return}let b=block.max(1);for by in (0..self.height).step_by(b as usize){for bx in (0..self.width).step_by(b as usize){let mut sum=[0u64;4];let mut n=0;for y in by..by.saturating_add(b).min(self.height){for x in bx..bx.saturating_add(b).min(self.width){let i=((y*self.width+x)*4)as usize;for(k,s)in sum.iter_mut().enumerate(){*s+=self.bgra[i+k]as u64}n+=1}}if n>0{for y in by..by.saturating_add(b).min(self.height){for x in bx..bx.saturating_add(b).min(self.width){let i=((y*self.width+x)*4)as usize;for(k,s)in sum.iter().enumerate(){self.bgra[i+k]=(s/n)as u8}}}}}}} 
pub fn valid(&self)->bool{self.width>0&&self.height>0&&self.width.checked_mul(self.height).and_then(|n|n.checked_mul(4)).map(|n|n as usize)==Some(self.bgra.len())}
pub fn blur(&mut self,r:u32){if r==0||!self.valid(){return}
let r=r.min(self.width.max(self.height))as i32;
let kernel:Vec<_>=(-r..=r).map(|x|(-2.*(x as f32/r as f32).powi(2)).exp()).collect();let sum=kernel.iter().sum::<f32>();
let w=self.width as i32;let h=self.height as i32;
for (dx,dy) in [(1,0),(0,1)]{let src=self.bgra.clone();for y in 0..h{for x in 0..w{let mut pixel=[0.;4];for (i,&k) in (-r..=r).zip(&kernel){let j=(((y+i*dy).clamp(0,h-1)*w+(x+i*dx).clamp(0,w-1))*4)as usize;
for c in 0..4{pixel[c]+=k*src[j+c]as f32}}
self.bgra[((y*w+x)*4)as usize..][..4].copy_from_slice(&pixel.map(|v|(v/sum).round()as u8))}}}}
}
use windows::{core::*,Win32::{Devices::Display::*,Foundation::*,Graphics::{Direct3D::*,Direct3D11::*,Dwm::*,Dxgi::{self,Common as DxgiCommon},Gdi::*,Imaging::*},System::{Com::*,DataExchange::*,Memory::*},UI::{WindowsAndMessaging::*,Controls::Dialogs::*}}};
use std::{path::{Path,PathBuf},os::windows::ffi::OsStringExt};
fn header(w:i32,h:i32)->BITMAPINFOHEADER{BITMAPINFOHEADER{biSize:size_of::<BITMAPINFOHEADER>()as u32,biWidth:w,biHeight:-h,biPlanes:1,biBitCount:32,biCompression:BI_RGB.0,..Default::default()}}

const SDR_REFERENCE_NITS:f32=80.0;
const HDR_TONE_KNEE:f32=0.97;
const HDR_TONE_CEILING:f32=0.99;
const FRAME_WAIT_MS:u32=50;
const FRAME_ATTEMPTS:usize=4;

#[derive(Clone,Copy,Default)]
struct DisplayConfigState{advanced_color_enabled:bool,sdr_white_scale:f32}
#[derive(Clone)]
struct GdiMonitor{hmonitor:HMONITOR,rect:RECT,device_name:String,advanced_color_enabled:bool,sdr_white_scale:f32}

fn sdr_white_scale_from_level(level:u32)->f32{
if level==0{1.0}else{(level as f32/1000.0).clamp(0.1,20.0)}
}

fn half_to_f32(bits:u16)->f32{
let sign=((bits as u32)&0x8000)<<16;
let exp=((bits>>10)&0x1f)as u32;
let mut mant=((bits&0x03ff)as u32)<<13;
let out=match exp{
0=>{
if mant==0{sign}else{
let mut e:i32=-14;
while mant&0x0080_0000==0{mant<<=1;e-=1}
sign|(((e+127)as u32)<<23)|((mant&0x007f_ffff)>>0)
}}
0x1f=>sign|(0xff<<23)|mant,
_=>sign|((exp+112)<<23)|mant,
};
f32::from_bits(out)
}

fn sanitize_scrgb(value:f32)->f32{
if value.is_nan()||value<=0.0{0.0}else if value.is_infinite(){65504.0}else{value.min(65504.0)}
}

fn safe_sdr_white_scale(scale:f32)->f32{
if scale.is_finite(){scale.clamp(0.1,20.0)}else{1.0}
}

fn tone_map_normalized_linear(mut rgb:[f32;3])->[f32;3]{
for channel in &mut rgb{*channel=sanitize_scrgb(*channel).min(65504.0)}
let peak=rgb[0].max(rgb[1]).max(rgb[2]);
if peak>HDR_TONE_KNEE{
let range=HDR_TONE_CEILING-HDR_TONE_KNEE;
let compressed=HDR_TONE_KNEE+range*(1.0-(-(peak-HDR_TONE_KNEE)/range).exp());
let gain=compressed/peak;
for channel in &mut rgb{*channel=(*channel*gain).clamp(0.0,1.0)}
}
rgb
}

fn tone_map_scrgb_linear(r:f32,g:f32,b:f32,sdr_white_scale:f32)->[f32;3]{
let scale=safe_sdr_white_scale(sdr_white_scale);
tone_map_normalized_linear([r/scale,g/scale,b/scale])
}

fn is_pq_color_space(color_space:DxgiCommon::DXGI_COLOR_SPACE_TYPE)->bool{
matches!(color_space,DxgiCommon::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020|DxgiCommon::DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020)
}

fn pq_code_to_nits(code:f32)->f32{
const M1:f32=2610.0/16384.0;
const M2:f32=2523.0/4096.0*128.0;
const C1:f32=3424.0/4096.0;
const C2:f32=2413.0/4096.0*32.0;
const C3:f32=2392.0/4096.0*32.0;
let code=code.clamp(0.0,1.0);
let powered=code.powf(1.0/M2);
let numerator=(powered-C1).max(0.0);
let denominator=(C2-C3*powered).max(f32::EPSILON);
10000.0*(numerator/denominator).powf(1.0/M1)
}

fn tone_map_pq2020(r:f32,g:f32,b:f32,sdr_white_scale:f32)->[f32;3]{
let scale=SDR_REFERENCE_NITS*safe_sdr_white_scale(sdr_white_scale);
let(r,g,b)=(pq_code_to_nits(r)/scale,pq_code_to_nits(g)/scale,pq_code_to_nits(b)/scale);
let rec709=[
1.660491*r-0.587641*g-0.072850*b,
-0.124550*r+1.132900*g-0.008349*b,
-0.018151*r-0.100579*g+1.118730*b,
];
tone_map_normalized_linear(rec709.map(|channel|channel.max(0.0)))
}

fn linear_to_srgb(channel:f32)->f32{
let channel=channel.clamp(0.0,1.0);
if channel<=0.0031308{12.92*channel}else{1.055*channel.powf(1.0/2.4)-0.055}
}

fn tone_map_scrgb_to_srgb(r:f32,g:f32,b:f32,sdr_white_scale:f32)->[u8;3]{
let rgb=tone_map_scrgb_linear(r,g,b,sdr_white_scale);
rgb.map(|channel|(linear_to_srgb(channel)*255.0).round()as u8)
}

unsafe fn display_config_states()->Vec<(String,DisplayConfigState)>{
let flags=QDC_ONLY_ACTIVE_PATHS;
let (mut path_count,mut mode_count)=(0u32,0u32);
let mut status=GetDisplayConfigBufferSizes(flags,&mut path_count,&mut mode_count);
if status!=ERROR_SUCCESS{return Vec::new()}
let mut paths=Vec::new();
for _ in 0..3{
let mut path_buf=vec![DISPLAYCONFIG_PATH_INFO::default();path_count as usize];
let mut mode_buf=vec![DISPLAYCONFIG_MODE_INFO::default();mode_count as usize];
let path_ptr=if path_buf.is_empty(){std::ptr::null_mut()}else{path_buf.as_mut_ptr()};
let mode_ptr=if mode_buf.is_empty(){std::ptr::null_mut()}else{mode_buf.as_mut_ptr()};
status=QueryDisplayConfig(flags,&mut path_count,path_ptr,&mut mode_count,mode_ptr,None);
if status==ERROR_SUCCESS{path_buf.truncate(path_count as usize);paths=path_buf;break}
if status!=ERROR_INSUFFICIENT_BUFFER{break}
}
let mut states=Vec::new();
for path in paths{
let mut source=DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
source.header=DISPLAYCONFIG_DEVICE_INFO_HEADER{
r#type:DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
size:size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>()as u32,
adapterId:path.sourceInfo.adapterId,
id:path.sourceInfo.id,
};
if DisplayConfigGetDeviceInfo(&mut source.header)!=0{continue}
let device_name=utf16_nul(&source.viewGdiDeviceName);
let mut color=DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
color.header=DISPLAYCONFIG_DEVICE_INFO_HEADER{
r#type:DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
size:size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>()as u32,
adapterId:path.targetInfo.adapterId,
id:path.targetInfo.id,
};
let advanced_color_enabled=DisplayConfigGetDeviceInfo(&mut color.header)==0&&(color.Anonymous.value&0x2)!=0;
let mut white=DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
white.header=DISPLAYCONFIG_DEVICE_INFO_HEADER{
r#type:DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
size:size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>()as u32,
adapterId:path.targetInfo.adapterId,
id:path.targetInfo.id,
};
let sdr_white_scale=if DisplayConfigGetDeviceInfo(&mut white.header)==0{sdr_white_scale_from_level(white.SDRWhiteLevel)}else{1.0};
states.push((device_name,DisplayConfigState{advanced_color_enabled,sdr_white_scale}));
}
states
}

fn utf16_nul(chars:&[u16])->String{
let len=chars.iter().position(|&c|c==0).unwrap_or(chars.len());
String::from_utf16_lossy(&chars[..len])
}

unsafe extern "system" fn enumerate_monitor(hmonitor:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->BOOL{
let monitors=&mut *(data.0 as *mut Vec<GdiMonitor>);
let mut info=MONITORINFOEXW::default();
info.monitorInfo.cbSize=size_of::<MONITORINFOEXW>()as u32;
if GetMonitorInfoW(hmonitor,&mut info.monitorInfo).as_bool(){
monitors.push(GdiMonitor{hmonitor,rect:info.monitorInfo.rcMonitor,device_name:utf16_nul(&info.szDevice),advanced_color_enabled:false,sdr_white_scale:1.0});
}
TRUE
}

fn monitor_name_matches(display_name:&str,device_name:&str)->bool{
display_name.trim_end_matches('\0').eq_ignore_ascii_case(device_name.trim_end_matches('\0'))
}

fn current_monitors()->Vec<GdiMonitor>{
let states=unsafe{display_config_states()};
let mut monitors:Vec<GdiMonitor>=Vec::new();
unsafe{let _=EnumDisplayMonitors(None,None,Some(enumerate_monitor),LPARAM((&raw mut monitors)as isize));}
for monitor in &mut monitors{
if let Some((_,state))=states.iter().find(|(name,_)|monitor_name_matches(name,&monitor.device_name)){
monitor.advanced_color_enabled=state.advanced_color_enabled;
monitor.sdr_white_scale=state.sdr_white_scale;
}
}
monitors
}

fn same_rect(a:RECT,b:RECT)->bool{a.left==b.left&&a.top==b.top&&a.right==b.right&&a.bottom==b.bottom}
fn find_monitor<'a>(monitors:&'a[GdiMonitor],hmonitor:HMONITOR,rect:RECT)->Option<&'a GdiMonitor>{
monitors.iter().find(|m|m.hmonitor.0==hmonitor.0).or_else(||monitors.iter().find(|m|same_rect(m.rect,rect)))
}

fn output_is_hdr(monitor:&GdiMonitor,desc:Option<&Dxgi::DXGI_OUTPUT_DESC1>)->bool{
monitor.advanced_color_enabled||desc.is_some_and(|desc|matches!(desc.ColorSpace,
DxgiCommon::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020|
DxgiCommon::DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020))
}

fn output_dimensions(rect:RECT)->Option<(usize,usize)>{
let width=rect.right.checked_sub(rect.left)?;
let height=rect.bottom.checked_sub(rect.top)?;
(width>0&&height>0).then_some((width as usize,height as usize))
}

fn normalize_rotation(rotation:DxgiCommon::DXGI_MODE_ROTATION)->DxgiCommon::DXGI_MODE_ROTATION{
match rotation{
DxgiCommon::DXGI_MODE_ROTATION_ROTATE90=>DxgiCommon::DXGI_MODE_ROTATION_ROTATE90,
DxgiCommon::DXGI_MODE_ROTATION_ROTATE180=>DxgiCommon::DXGI_MODE_ROTATION_ROTATE180,
DxgiCommon::DXGI_MODE_ROTATION_ROTATE270=>DxgiCommon::DXGI_MODE_ROTATION_ROTATE270,
_=>DxgiCommon::DXGI_MODE_ROTATION_IDENTITY,
}
}

fn rotated_dimensions(width:usize,height:usize,rotation:DxgiCommon::DXGI_MODE_ROTATION)->(usize,usize){
match normalize_rotation(rotation){
DxgiCommon::DXGI_MODE_ROTATION_ROTATE90|DxgiCommon::DXGI_MODE_ROTATION_ROTATE270=>(height,width),
_=>(width,height),
}
}

fn destination_position(x:usize,y:usize,src_width:usize,src_height:usize,rotation:DxgiCommon::DXGI_MODE_ROTATION)->(usize,usize){
match normalize_rotation(rotation){
DxgiCommon::DXGI_MODE_ROTATION_ROTATE90=>(src_height-1-y,x),
DxgiCommon::DXGI_MODE_ROTATION_ROTATE180=>(src_width-1-x,src_height-1-y),
DxgiCommon::DXGI_MODE_ROTATION_ROTATE270=>(y,src_width-1-x),
_=>(x,y),
}
}

fn effective_rotation(src_width:usize,src_height:usize,rect:RECT,rotation:DxgiCommon::DXGI_MODE_ROTATION)->DxgiCommon::DXGI_MODE_ROTATION{
let Some((target_width,target_height))=output_dimensions(rect)else{return DxgiCommon::DXGI_MODE_ROTATION_IDENTITY};
let rotation=normalize_rotation(rotation);
if rotated_dimensions(src_width,src_height,rotation)==(target_width,target_height){rotation}else{DxgiCommon::DXGI_MODE_ROTATION_IDENTITY}
}

fn convert_float_surface(data:&[u8],row_pitch:usize,width:usize,height:usize,rotation:DxgiCommon::DXGI_MODE_ROTATION,sdr_white_scale:f32)->Result<CapturedImage>{
let row_bytes=width.checked_mul(8).ok_or(E_INVALIDARG)?;
let source_bytes=row_pitch.checked_mul(height).ok_or(E_INVALIDARG)?;
if row_pitch<row_bytes||data.len()<source_bytes{return Err(E_INVALIDARG.into())}
let(dst_width,dst_height)=rotated_dimensions(width,height,rotation);
let output_bytes=dst_width.checked_mul(dst_height).and_then(|n|n.checked_mul(4)).ok_or(E_INVALIDARG)?;
let mut output=vec![0u8;output_bytes];
for y in 0..height{
let row=&data[y*row_pitch..y*row_pitch+row_bytes];
for x in 0..width{
let offset=x*8;
let red=half_to_f32(u16::from_le_bytes([row[offset],row[offset+1]]));
let green=half_to_f32(u16::from_le_bytes([row[offset+2],row[offset+3]]));
let blue=half_to_f32(u16::from_le_bytes([row[offset+4],row[offset+5]]));
let rgb=tone_map_scrgb_to_srgb(red,green,blue,sdr_white_scale);
let(dst_x,dst_y)=destination_position(x,y,width,height,rotation);
let index=(dst_y*dst_width+dst_x)*4;
output[index]=rgb[2];output[index+1]=rgb[1];output[index+2]=rgb[0];output[index+3]=255;
}
}
Ok(CapturedImage::new(dst_width as u32,dst_height as u32,output))
}

fn convert_pq2020_surface(data:&[u8],row_pitch:usize,width:usize,height:usize,rotation:DxgiCommon::DXGI_MODE_ROTATION,sdr_white_scale:f32)->Result<CapturedImage>{
let row_bytes=width.checked_mul(4).ok_or(E_INVALIDARG)?;
let source_bytes=row_pitch.checked_mul(height).ok_or(E_INVALIDARG)?;
if row_pitch<row_bytes||data.len()<source_bytes{return Err(E_INVALIDARG.into())}
let(dst_width,dst_height)=rotated_dimensions(width,height,rotation);
let output_bytes=dst_width.checked_mul(dst_height).and_then(|n|n.checked_mul(4)).ok_or(E_INVALIDARG)?;
let mut output=vec![0u8;output_bytes];
for y in 0..height{
let row=&data[y*row_pitch..y*row_pitch+row_bytes];
for x in 0..width{
let offset=x*4;
let packed=u32::from_le_bytes([row[offset],row[offset+1],row[offset+2],row[offset+3]]);
let red=((packed&0x03ff)as f32)/1023.0;
let green=(((packed>>10)&0x03ff)as f32)/1023.0;
let blue=(((packed>>20)&0x03ff)as f32)/1023.0;
let rgb=tone_map_pq2020(red,green,blue,sdr_white_scale).map(|channel|(linear_to_srgb(channel)*255.0).round()as u8);
let(dst_x,dst_y)=destination_position(x,y,width,height,rotation);
let index=(dst_y*dst_width+dst_x)*4;
output[index]=rgb[2];output[index+1]=rgb[1];output[index+2]=rgb[0];output[index+3]=255;
}
}
Ok(CapturedImage::new(dst_width as u32,dst_height as u32,output))
}

fn acquired_frame_is_usable(last_present_nonzero:bool,accumulated_nonzero:bool,has_content:bool)->bool{
last_present_nonzero||accumulated_nonzero||has_content
}

fn image_has_content(image:&CapturedImage)->bool{
image.bgra.chunks_exact(4).any(|pixel|pixel[0]!=0||pixel[1]!=0||pixel[2]!=0)
}

unsafe fn nudge_desktop_composition(){
let Ok(window)=CreateWindowExW(WS_EX_LAYERED|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,w!("STATIC"),None,WS_POPUP,0,0,2,2,None,None,None,None)else{return};
let _=SetLayeredWindowAttributes(window,COLORREF(0),0,LWA_ALPHA);
let _=ShowWindow(window,SW_SHOWNOACTIVATE);
let _=DwmFlush();
let _=DestroyWindow(window);
let _=DwmFlush();
}

unsafe fn decode_duplicated_frame(resource:&Dxgi::IDXGIResource,device:&ID3D11Device,context:&ID3D11DeviceContext,duplication_desc:&Dxgi::DXGI_OUTDUPL_DESC,color_space:Option<DxgiCommon::DXGI_COLOR_SPACE_TYPE>,sdr_white_scale:f32,fallback_rotation:DxgiCommon::DXGI_MODE_ROTATION,rect:RECT)->Result<CapturedImage>{
let texture:ID3D11Texture2D=resource.cast()?;
let mut texture_desc=D3D11_TEXTURE2D_DESC::default();
texture.GetDesc(&mut texture_desc);
if texture_desc.Width==0||texture_desc.Height==0{return Err(E_FAIL.into())}
let staging_desc=D3D11_TEXTURE2D_DESC{
Width:texture_desc.Width,
Height:texture_desc.Height,
MipLevels:1,
ArraySize:1,
Format:texture_desc.Format,
SampleDesc:DxgiCommon::DXGI_SAMPLE_DESC{Count:1,Quality:0},
Usage:D3D11_USAGE_STAGING,
BindFlags:0,
CPUAccessFlags:D3D11_CPU_ACCESS_READ.0 as u32,
MiscFlags:0,
};
let mut staging=None;
device.CreateTexture2D(&staging_desc,None,Some(&mut staging))?;
let staging=staging.ok_or(E_FAIL)?;
context.CopyResource(&staging,&texture);
let mut mapped=D3D11_MAPPED_SUBRESOURCE::default();
context.Map(&staging,0,D3D11_MAP_READ,0,Some(&mut mapped))?;
let converted=(||->Result<CapturedImage>{
if mapped.pData.is_null(){return Err(E_FAIL.into())}
let width=texture_desc.Width as usize;
let height=texture_desc.Height as usize;
let row_pitch=mapped.RowPitch as usize;
let rotation=effective_rotation(width,height,rect,if duplication_desc.Rotation!=DxgiCommon::DXGI_MODE_ROTATION_UNSPECIFIED{duplication_desc.Rotation}else{fallback_rotation});
let(dst_width,dst_height)=rotated_dimensions(width,height,rotation);
if output_dimensions(rect)!=Some((dst_width,dst_height)){return Err(E_FAIL.into())}
let bytes=row_pitch.checked_mul(height).ok_or(E_INVALIDARG)?;
let data=std::slice::from_raw_parts(mapped.pData.cast::<u8>(),bytes);
match texture_desc.Format{
DxgiCommon::DXGI_FORMAT_R16G16B16A16_FLOAT=>convert_float_surface(data,row_pitch,width,height,rotation,sdr_white_scale),
DxgiCommon::DXGI_FORMAT_R10G10B10A2_UNORM if color_space.is_some_and(is_pq_color_space)=>convert_pq2020_surface(data,row_pitch,width,height,rotation,sdr_white_scale),
_=>Err(Dxgi::DXGI_ERROR_UNSUPPORTED.into()),
}
})();
context.Unmap(&staging,0);
converted
}

unsafe fn capture_hdr_output(adapter:&Dxgi::IDXGIAdapter1,output:&Dxgi::IDXGIOutput,sdr_white_scale:f32,color_space:Option<DxgiCommon::DXGI_COLOR_SPACE_TYPE>,fallback_rotation:DxgiCommon::DXGI_MODE_ROTATION,rect:RECT)->Result<CapturedImage>{
let dxgi_adapter:Dxgi::IDXGIAdapter=adapter.cast()?;
let(mut device,mut context)=(None,None);
D3D11CreateDevice(
&dxgi_adapter,
D3D_DRIVER_TYPE_UNKNOWN,
HMODULE::default(),
D3D11_CREATE_DEVICE_BGRA_SUPPORT,
Some(&[D3D_FEATURE_LEVEL_11_0,D3D_FEATURE_LEVEL_10_1,D3D_FEATURE_LEVEL_10_0]),
D3D11_SDK_VERSION,
Some(&mut device),
None,
Some(&mut context),
)?;
let device=device.ok_or(E_FAIL)?;
let context=context.ok_or(E_FAIL)?;
let formats=[DxgiCommon::DXGI_FORMAT_R16G16B16A16_FLOAT,DxgiCommon::DXGI_FORMAT_R10G10B10A2_UNORM];
let output5=output.cast::<Dxgi::IDXGIOutput5>()?;
let duplication=output5.DuplicateOutput1(&device,0,&formats)?;
let duplication_desc=duplication.GetDesc();
for _ in 0..FRAME_ATTEMPTS{
let mut info=Dxgi::DXGI_OUTDUPL_FRAME_INFO::default();
let mut resource=None;
match duplication.AcquireNextFrame(FRAME_WAIT_MS,&mut info,&mut resource){
Ok(())=>{
if let Some(resource)=resource{
let decoded=decode_duplicated_frame(&resource,&device,&context,&duplication_desc,color_space,sdr_white_scale,fallback_rotation,rect);
let _=duplication.ReleaseFrame();
drop(resource);
let image=decoded?;
if acquired_frame_is_usable(info.LastPresentTime!=0,info.AccumulatedFrames!=0,image_has_content(&image)){return Ok(image)}
}else{
let _=duplication.ReleaseFrame();
}
}
Err(error) if error.code()==Dxgi::DXGI_ERROR_WAIT_TIMEOUT=>{}
Err(error)=>return Err(error),
}
nudge_desktop_composition();
}
Err(Dxgi::DXGI_ERROR_WAIT_TIMEOUT.into())
}

fn overlay_image(base:&mut CapturedImage,overlay:&CapturedImage,offset_x:i32,offset_y:i32){
if !base.valid()||!overlay.valid(){return}
let base_width=base.width as i64;
let base_height=base.height as i64;
let overlay_width=overlay.width as i64;
let overlay_height=overlay.height as i64;
let offset_x=offset_x as i64;
let offset_y=offset_y as i64;
let dst_left=offset_x.max(0);
let dst_top=offset_y.max(0);
let dst_right=(offset_x+overlay_width).min(base_width);
let dst_bottom=(offset_y+overlay_height).min(base_height);
if dst_left>=dst_right||dst_top>=dst_bottom{return}
let src_left=(dst_left-offset_x)as usize;
let src_top=(dst_top-offset_y)as usize;
let copy_width=(dst_right-dst_left)as usize;
let copy_height=(dst_bottom-dst_top)as usize;
let src_stride=overlay.width as usize*4;
let dst_stride=base.width as usize*4;
for row in 0..copy_height{
let src=(src_top+row)*src_stride+src_left*4;
let dst=((dst_top as usize+row)*dst_stride)+(dst_left as usize)*4;
base.bgra[dst..dst+copy_width*4].copy_from_slice(&overlay.bgra[src..src+copy_width*4]);
}
}

unsafe fn overlay_hdr_displays(image:&mut CapturedImage,virtual_x:i32,virtual_y:i32)->Result<()>{
let monitors=current_monitors();
if monitors.is_empty(){return Err(E_FAIL.into())}
let factory=Dxgi::CreateDXGIFactory1::<Dxgi::IDXGIFactory1>()?;
let mut captured_rects=Vec::new();
for adapter_index in 0..{
let Ok(adapter)=factory.EnumAdapters1(adapter_index)else{break};
for output_index in 0..{
let Ok(output)=adapter.EnumOutputs(output_index)else{break};
let Ok(base_desc)=output.GetDesc()else{continue};
if !base_desc.AttachedToDesktop.as_bool(){continue}
let desc1=output.cast::<Dxgi::IDXGIOutput6>().ok().and_then(|output|output.GetDesc1().ok());
let Some(monitor)=find_monitor(&monitors,base_desc.Monitor,base_desc.DesktopCoordinates)else{
if desc1.as_ref().is_some_and(|desc|is_pq_color_space(desc.ColorSpace)){return Err(E_FAIL.into())}
continue
};
if !output_is_hdr(monitor,desc1.as_ref()){continue}
let rect=desc1.as_ref().map(|desc|desc.DesktopCoordinates).unwrap_or(base_desc.DesktopCoordinates);
let rotation=desc1.as_ref().map(|desc|desc.Rotation).unwrap_or(DxgiCommon::DXGI_MODE_ROTATION_IDENTITY);
let color_space=desc1.as_ref().map(|desc|desc.ColorSpace);
let overlay=capture_hdr_output(&adapter,&output,monitor.sdr_white_scale,color_space,rotation,rect)?;
overlay_image(image,&overlay,rect.left-virtual_x,rect.top-virtual_y);
captured_rects.push(rect);
}
}
for monitor in &monitors{
if monitor.advanced_color_enabled&&!captured_rects.iter().any(|&rect|same_rect(rect,monitor.rect)){return Err(Dxgi::DXGI_ERROR_NOT_FOUND.into())}
}
Ok(())
}

fn capture_gdi_rect(x:i32,y:i32,w:i32,h:i32)->Result<CapturedImage>{unsafe{
let len=w.checked_mul(h).and_then(|n|n.checked_mul(4)).filter(|&n|n>0).ok_or(E_INVALIDARG)?;
let dc=GetDC(None);if dc.is_invalid(){return Err(Error::from_win32())}
let mem=CreateCompatibleDC(dc);
let result=(||{if mem.is_invalid(){return Err(Error::from_win32())}
let mut ptr=std::ptr::null_mut();let bmp=CreateDIBSection(dc,&BITMAPINFO{bmiHeader:header(w,h),..Default::default()},DIB_RGB_COLORS,&mut ptr,None,0)?;
let old=SelectObject(mem,bmp);let ok=BitBlt(mem,0,0,w,h,dc,x,y,SRCCOPY|CAPTUREBLT);
let _=GdiFlush();let _=SelectObject(mem,old);
let data=ok.map(|_|std::slice::from_raw_parts(ptr.cast::<u8>(),len as usize).to_vec());let _=DeleteObject(bmp);
let mut data=data?;for a in data.iter_mut().skip(3).step_by(4){*a=255}Ok(CapturedImage::new(w as u32,h as u32,data))})();
let _=DeleteDC(mem);ReleaseDC(None,dc);result}}

pub fn capture_virtual_desktop()->Result<CapturedImage>{
let(x,y,w,h)=(unsafe{GetSystemMetrics(SM_XVIRTUALSCREEN)},unsafe{GetSystemMetrics(SM_YVIRTUALSCREEN)},unsafe{GetSystemMetrics(SM_CXVIRTUALSCREEN)},unsafe{GetSystemMetrics(SM_CYVIRTUALSCREEN)});
let mut image=capture_gdi_rect(x,y,w,h)?;
unsafe{overlay_hdr_displays(&mut image,x,y)?}
Ok(image)
}
pub fn self_test_capture_pipeline()->bool{
let monitors=current_monitors();
if monitors.is_empty(){return false}
let(w,h)=(unsafe{GetSystemMetrics(SM_CXVIRTUALSCREEN)},unsafe{GetSystemMetrics(SM_CYVIRTUALSCREEN)});
matches!(capture_virtual_desktop(),Ok(image) if image.valid()&&image.width==w as u32&&image.height==h as u32)
}
pub fn visible_windows()->Result<Vec<(HWND,RECT)>>{
unsafe extern "system" fn visit(hwnd:HWND,p:LPARAM)->BOOL{
let mut cloak=0u32;let mut r=RECT::default();
if IsWindowVisible(hwnd).as_bool()&&!IsIconic(hwnd).as_bool(){
let _=DwmGetWindowAttribute(hwnd,DWMWA_CLOAKED,(&raw mut cloak).cast(),4);
if cloak==0&&(DwmGetWindowAttribute(hwnd,DWMWA_EXTENDED_FRAME_BOUNDS,(&raw mut r).cast(),16).is_ok()||GetWindowRect(hwnd,&mut r).is_ok())&&r.right>r.left&&r.bottom>r.top{(*(p.0 as *mut Vec<(HWND,RECT)>)).push((hwnd,r))}}TRUE}
let mut list=Vec::new();unsafe{EnumWindows(Some(visit),LPARAM(&raw mut list as isize))?}Ok(list)}
impl CapturedImage{
pub fn copy_clipboard(&self,owner:HWND)->Result<()>{if !self.valid()||owner.is_invalid(){return Err(E_INVALIDARG.into())}
unsafe{let n=size_of::<BITMAPINFOHEADER>();let mem=GlobalAlloc(GMEM_MOVEABLE,n+self.bgra.len())?;
let result=(||{let ptr=GlobalLock(mem);if ptr.is_null(){return Err(Error::from_win32())}
ptr.cast::<BITMAPINFOHEADER>().write(header(self.width as i32,self.height as i32));ptr.cast::<u8>().add(n).copy_from_nonoverlapping(self.bgra.as_ptr(),self.bgra.len());let _=GlobalUnlock(mem);
OpenClipboard(owner)?;const CF_DIB:u32=8;let res=EmptyClipboard().and_then(|_|SetClipboardData(CF_DIB,HANDLE(mem.0))).map(drop);let _=CloseClipboard();res})();
if result.is_err(){let _=GlobalFree(mem);}result}}
pub fn save(&self,path:&Path,jpeg:bool)->Result<()>{if !self.valid(){return Err(E_INVALIDARG.into())}
let _com=crate::Com::new()?;unsafe{
let factory:IWICImagingFactory=CoCreateInstance(&CLSID_WICImagingFactory,None,CLSCTX_INPROC_SERVER)?;
let stream=factory.CreateStream()?;stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()),GENERIC_WRITE.0)?;
let encoder=factory.CreateEncoder(if jpeg{&GUID_ContainerFormatJpeg}else{&GUID_ContainerFormatPng},std::ptr::null())?;
encoder.Initialize(&stream,WICBitmapEncoderNoCache)?;
let mut frame=None;encoder.CreateNewFrame(&mut frame,std::ptr::null_mut())?;let frame=frame.ok_or(E_FAIL)?;
frame.Initialize(None)?;frame.SetSize(self.width,self.height)?;
let mut fmt=GUID_WICPixelFormat24bppBGR;frame.SetPixelFormat(&mut fmt)?;
if fmt!=GUID_WICPixelFormat24bppBGR{return Err(E_FAIL.into())}
let data:Vec<_>=self.bgra.chunks_exact(4).flat_map(|v|v[..3].iter().copied()).collect();
frame.WritePixels(self.height,self.width*3,&data)?;frame.Commit()?;encoder.Commit()}}
pub fn save_dialog(&self,owner:HWND)->Result<Option<PathBuf>>{unsafe{
let mut buf=[0;32768];let mut dialog=OPENFILENAMEW{lStructSize:size_of::<OPENFILENAMEW>()as u32,hwndOwner:owner,lpstrFile:PWSTR(buf.as_mut_ptr()),nMaxFile:buf.len()as u32,lpstrFilter:w!("PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0"),nFilterIndex:1,Flags:OFN_OVERWRITEPROMPT|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR,..Default::default()};
if !GetSaveFileNameW(&mut dialog).as_bool(){return if CommDlgExtendedError().0==0{Ok(None)}else{Err(E_FAIL.into())}}
let mut path=PathBuf::from(std::ffi::OsString::from_wide(&buf[..buf.iter().position(|&x|x==0).unwrap_or(buf.len())]));
let jpeg=match path.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(){"jpeg"|"jpg"=>true,"png"=>false,_=>dialog.nFilterIndex==2};
if path.extension().is_none(){path.set_extension(if jpeg{"jpg"}else{"png"});if path.exists(){return Err(ERROR_FILE_EXISTS.to_hresult().into())}}
self.save(&path,jpeg)?;Ok(Some(path))}}
}

pub fn copy_bgra_to_clipboard(image:&CapturedImage)->Result<()>{
    unsafe {
        let owner=CreateWindowExW(Default::default(),w!("STATIC"),None,WS_POPUP,0,0,0,0,None,None,None,None)?;
        let result=image.copy_clipboard(owner);
        let _=DestroyWindow(owner);
        result
    }
}

#[cfg(test)]
mod tests{
use super::*;

#[test]
fn half_float_decodes_ieee754_boundaries(){
assert_eq!(half_to_f32(0x0000),0.0);
assert!(half_to_f32(0x8000).is_sign_negative());
assert_eq!(half_to_f32(0x8000),0.0);
assert_eq!(half_to_f32(0x3c00),1.0);
assert_eq!(half_to_f32(0x4200),3.0);
assert_eq!(half_to_f32(0xc000),-2.0);
assert_eq!(half_to_f32(0x0001),2f32.powi(-24));
assert_eq!(half_to_f32(0x03ff),1023.0*2f32.powi(-24));
assert_eq!(half_to_f32(0x0400),2f32.powi(-14));
assert_eq!(half_to_f32(0x7bff),65504.0);
assert!(half_to_f32(0x7c00).is_infinite()&&half_to_f32(0x7c00).is_sign_positive());
assert!(half_to_f32(0xfc00).is_infinite()&&half_to_f32(0xfc00).is_sign_negative());
assert!(half_to_f32(0x7c01).is_nan());
assert!(half_to_f32(0x7e00).is_nan());
assert!(half_to_f32(0xffff).is_nan());
}

#[test]
fn hdr_tone_mapping_preserves_sdr_and_compresses_highlights(){
let white=tone_map_scrgb_to_srgb(3.0,3.0,3.0,3.0);
assert!(white[0]>=250&&white[0]<255);
assert_eq!(white[0],white[1]);
assert_eq!(white[1],white[2]);
let middle=tone_map_scrgb_to_srgb(0.642,0.642,0.642,3.0);
assert!((middle[0]as i32-128).abs()<=1);
assert_eq!(middle[0],middle[1]);
assert_eq!(middle[1],middle[2]);

let hdr=tone_map_scrgb_to_srgb(10.0,10.0,10.0,3.0);
assert!(hdr[0]>white[0]&&hdr[0]<255);

let direct_rgb=[10.0f32,5.0,2.0].map(|channel|(linear_to_srgb((channel/3.0).clamp(0.0,1.0))*255.0).round()as u8);
let mapped_linear=tone_map_scrgb_linear(10.0,5.0,2.0,3.0);
assert!((mapped_linear[0]/mapped_linear[1]-2.0).abs()<0.001);
assert!((mapped_linear[0]/mapped_linear[2]-5.0).abs()<0.001);
assert!(mapped_linear[0]<=1.0);
assert!(mapped_linear[0]>0.9);
let mapped=tone_map_scrgb_to_srgb(10.0,5.0,2.0,3.0);
assert!(mapped[0]<direct_rgb[0]);
assert!(mapped.iter().map(|&v|v as u32).sum::<u32>()<direct_rgb.iter().map(|&v|v as u32).sum::<u32>());

let sdr=tone_map_scrgb_linear(0.5,0.2,0.8,1.0);
assert_eq!(sdr,[0.5,0.2,0.8]);

let sanitized=tone_map_scrgb_linear(f32::NAN,f32::INFINITY,-1.0,3.0);
assert_eq!(sanitized[0],0.0);
assert!(sanitized[1].is_finite()&&sanitized[1]<=1.0&&sanitized[1]>0.9);
assert_eq!(sanitized[2],0.0);
}

#[test]
fn sdr_white_level_is_normalized_and_protected(){
assert_eq!(sdr_white_scale_from_level(1000),1.0);
assert_eq!(sdr_white_scale_from_level(3000),3.0);
assert_eq!(sdr_white_scale_from_level(0),1.0);
assert_eq!(sdr_white_scale_from_level(500),0.5);
assert_eq!(sdr_white_scale_from_level(2250),2.25);
assert_eq!(safe_sdr_white_scale(f32::NAN),1.0);
}

#[test]
fn local_hdr_reference_gray_uses_sdr_white_scale(){
let raw=0.4855957;
assert_eq!(tone_map_scrgb_to_srgb(raw,raw,raw,2.25),[128,128,128]);
assert_eq!(tone_map_scrgb_to_srgb(raw,raw,raw,1.0),[185,185,185]);
}

#[test]
fn zero_timestamp_frame_is_accepted_when_it_contains_desktop_content(){
assert!(!acquired_frame_is_usable(false,false,false));
assert!(acquired_frame_is_usable(false,false,true));
assert!(acquired_frame_is_usable(true,false,false));
assert!(acquired_frame_is_usable(false,true,false));
}

#[test]
fn display_device_names_are_nul_trimmed_and_case_insensitive(){
assert!(monitor_name_matches("\\\\.\\DISPLAY1\0","\\\\.\\display1"));
assert!(!monitor_name_matches("\\\\.\\DISPLAY1","\\\\.\\DISPLAY10"));
}

#[test]
fn pq2020_is_decoded_to_relative_linear_rec709(){
assert!(is_pq_color_space(DxgiCommon::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020));
assert!(is_pq_color_space(DxgiCommon::DXGI_COLOR_SPACE_RGB_STUDIO_G2084_NONE_P2020));
assert!(!is_pq_color_space(DxgiCommon::DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709));
assert_eq!(pq_code_to_nits(0.0),0.0);
assert!((pq_code_to_nits(0.5080784)-100.0).abs()<0.02);
assert!((pq_code_to_nits(1.0)-10000.0).abs()<0.1);
let rgb=tone_map_pq2020(0.5080784,0.5080784,0.5080784,2.25);
let expected=100.0/(80.0*2.25);
assert!((rgb[0]-expected).abs()<0.001);
assert!((rgb[1]-expected).abs()<0.001);
assert!((rgb[2]-expected).abs()<0.001);
let source=[0u32,300,600,900].map(|code|code|(code<<10)|(code<<20)|(3<<30));
let mut packed=Vec::new();
for value in source{
packed.extend_from_slice(&value.to_le_bytes());
}
let image=convert_pq2020_surface(&packed,16,4,1,DxgiCommon::DXGI_MODE_ROTATION_IDENTITY,2.25).unwrap();
assert_eq!(image.bgra[..4],[0,0,0,255]);
assert!(image.bgra[4..7].iter().all(|&channel|channel>0&&channel<255));
assert!(image.bgra[12..15].iter().all(|&channel|channel>0&&channel<255));
assert!(image.bgra.chunks_exact(4).all(|pixel|pixel[3]==255));
}

#[test]
fn scrgb_surface_conversion_honors_row_pitch_rotation_and_alpha(){
let mut source=vec![0u8;16*2];
let write=|source:&mut Vec<u8>,x:usize,y:usize,value:u16|{
let offset=y*16+x*8;
for channel in 0..4{
let bits=if channel==3{0x3c00}else{value};
source[offset+channel*2..offset+channel*2+2].copy_from_slice(&bits.to_le_bytes());
}
};
write(&mut source,0,0,0x3c00);
write(&mut source,1,0,0x0000);
write(&mut source,0,1,0x0000);
write(&mut source,1,1,0x3c00);
let image=convert_float_surface(&source,16,2,2,DxgiCommon::DXGI_MODE_ROTATION_ROTATE90,1.0).unwrap();
assert_eq!((image.width,image.height),(2,2));
let pixel=|x:usize,y:usize|{
let offset=(y*2+x)*4;
[image.bgra[offset+2],image.bgra[offset+1],image.bgra[offset],image.bgra[offset+3]]
};
let white=pixel(1,0);
assert!(white[0]>=250&&white[0]<255);
assert_eq!(white[0],white[1]);
assert_eq!(white[1],white[2]);
assert_eq!(white[3],255);
assert_eq!(pixel(1,1),[0,0,0,255]);
assert_eq!(pixel(0,0),[0,0,0,255]);
let white=pixel(0,1);
assert!(white[0]>=250&&white[0]<255);
assert_eq!(white[3],255);

let portrait=RECT{left:0,top:0,right:768,bottom:1024};
let landscape=RECT{left:0,top:0,right:1024,bottom:768};
assert_eq!(effective_rotation(1024,768,portrait,DxgiCommon::DXGI_MODE_ROTATION_ROTATE90),DxgiCommon::DXGI_MODE_ROTATION_ROTATE90);
assert_eq!(effective_rotation(768,1024,portrait,DxgiCommon::DXGI_MODE_ROTATION_ROTATE90),DxgiCommon::DXGI_MODE_ROTATION_IDENTITY);
assert_eq!(effective_rotation(1024,768,landscape,DxgiCommon::DXGI_MODE_ROTATION_ROTATE180),DxgiCommon::DXGI_MODE_ROTATION_ROTATE180);
}

}
