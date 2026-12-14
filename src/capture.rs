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
use windows::{core::*,Win32::{Foundation::*,Graphics::{Gdi::*,Dwm::*,Imaging::*},System::{Com::*,DataExchange::*,Memory::*},UI::{WindowsAndMessaging::*,Controls::Dialogs::*}}};
use std::{path::{Path,PathBuf},os::windows::ffi::OsStringExt};
fn header(w:i32,h:i32)->BITMAPINFOHEADER{BITMAPINFOHEADER{biSize:size_of::<BITMAPINFOHEADER>()as u32,biWidth:w,biHeight:-h,biPlanes:1,biBitCount:32,biCompression:BI_RGB.0,..Default::default()}}
pub fn capture_virtual_desktop()->Result<CapturedImage>{unsafe{
let (x,y,w,h)=(GetSystemMetrics(SM_XVIRTUALSCREEN),GetSystemMetrics(SM_YVIRTUALSCREEN),GetSystemMetrics(SM_CXVIRTUALSCREEN),GetSystemMetrics(SM_CYVIRTUALSCREEN));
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
