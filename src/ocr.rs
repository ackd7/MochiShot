use windows::{Media::Ocr::OcrEngine,Graphics::Imaging::*,Storage::Streams::DataWriter,Win32::System::WinRT::*,core::*};
fn run(f:impl FnOnce(OcrEngine)->Result<String>+Send)->std::result::Result<String,String>{
std::thread::scope(|s|s.spawn(move||unsafe{
RoInitialize(RO_INIT_MULTITHREADED).map_err(|e|e.to_string())?;
let r=OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e|format!("OCR language unavailable: {e}")).and_then(|engine|f(engine).map_err(|e|e.to_string()));
RoUninitialize();r}).join().map_err(|_|"OCR thread failed")?)}
pub fn initialize()->std::result::Result<(),String>{run(|_|Ok(String::new())).map(drop)}
pub fn recognize_bgra(width:u32,height:u32,pixels:&[u8])->std::result::Result<String,String>{
if width==0||height==0||width.checked_mul(height).and_then(|v|v.checked_mul(4)).map(|n|n as usize)!=Some(pixels.len()){return Err("Invalid BGRA".into())}
run(|engine|{let writer=DataWriter::new()?;writer.WriteBytes(pixels)?;
let bitmap=SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?,BitmapPixelFormat::Bgra8,width as i32,height as i32)?;
Ok(engine.RecognizeAsync(&bitmap)?.get()?.Text()?.to_string())})}

