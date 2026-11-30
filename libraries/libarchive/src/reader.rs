use std::any::Any;
use std::default::Default;
use std::ffi::CString;
use std::io::{self, Read, Seek, SeekFrom};
use std::mem;
use std::path::Path;
use std::ptr;
use std::slice;

use libarchive3_sys::ffi;
use libc::{c_void, ssize_t};

use archive::{Entry, Handle, ReadCompression, ReadFilter, ReadFormat};
use error::{ArchiveError, ArchiveResult};

const BLOCK_SIZE: usize = 10240;

// libarchive3-sys 0.1 declares these callbacks as pointers to function-pointer
// storage, rather than as function pointers. Bind the actual C signatures.
extern "C" {
    fn archive_read_support_format_zip_seekable(archive: *mut ffi::Struct_archive) -> libc::c_int;
    fn archive_read_set_seek_callback(
        archive: *mut ffi::Struct_archive,
        callback: Option<ffi::archive_seek_callback>,
    ) -> libc::c_int;
    fn archive_read_open2(
        archive: *mut ffi::Struct_archive,
        data: *mut c_void,
        open: Option<ffi::archive_open_callback>,
        read: Option<ffi::archive_read_callback>,
        skip: Option<ffi::archive_skip_callback>,
        close: Option<ffi::archive_close_callback>,
    ) -> libc::c_int;
}

unsafe extern "C" fn stream_read_callback(
    handle: *mut ffi::Struct_archive,
    data: *mut c_void,
    buff: *mut *const c_void,
) -> ssize_t {
    let pipe: &mut Pipe = &mut *(data as *mut Pipe);
    *buff = pipe.buffer.as_mut_ptr() as *mut c_void;
    match pipe.read_bytes() {
        Ok(size) => size as ssize_t,
        Err(e) => {
            set_io_error(handle, e);
            -1 as ssize_t
        }
    }
}

unsafe fn set_io_error(handle: *mut ffi::Struct_archive, error: io::Error) {
    let desc = CString::new(error.to_string().replace('\0', "?")).unwrap();
    ffi::archive_set_error(
        handle,
        error.raw_os_error().unwrap_or(0),
        b"%s\0".as_ptr() as _,
        desc.as_ptr(),
    );
}

unsafe extern "C" fn stream_seek_callback(
    handle: *mut ffi::Struct_archive,
    data: *mut c_void,
    offset: i64,
    whence: libc::c_int,
) -> i64 {
    let pipe = &mut *(data as *mut Pipe);
    let position = match whence {
        libc::SEEK_SET if offset >= 0 => SeekFrom::Start(offset as u64),
        libc::SEEK_CUR => SeekFrom::Current(offset),
        libc::SEEK_END => SeekFrom::End(offset),
        _ => return ffi::ARCHIVE_FATAL as i64,
    };
    match pipe.reader.seek(position).and_then(|n| {
        if n <= i64::MAX as u64 {
            Ok(n as i64)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Archive offset out of range",
            ))
        }
    }) {
        Ok(n) => n,
        Err(error) => {
            set_io_error(handle, error);
            ffi::ARCHIVE_FATAL as i64
        }
    }
}

unsafe extern "C" fn stream_skip_callback(
    handle: *mut ffi::Struct_archive,
    data: *mut c_void,
    request: i64,
) -> i64 {
    if stream_seek_callback(handle, data, request, libc::SEEK_CUR) < 0 {
        ffi::ARCHIVE_FATAL as i64
    } else {
        request
    }
}

pub trait Reader: Handle {
    fn entry(&mut self) -> &mut ReaderEntry;

    /// Unlike next_header, distinguish a clean EOF from a corrupt archive.
    fn next_header_checked(&mut self) -> ArchiveResult<Option<&mut ReaderEntry>> {
        let result =
            unsafe { ffi::archive_read_next_header(self.handle(), &mut self.entry().handle) };
        match result {
            ffi::ARCHIVE_OK => Ok(Some(self.entry())),
            ffi::ARCHIVE_EOF => Ok(None),
            _ => Err(ArchiveError::Sys(self.err_code(), self.err_msg())),
        }
    }

    fn header_position(&self) -> i64 {
        unsafe { ffi::archive_read_header_position(self.handle()) }
    }

    /// Read entry data as a byte stream, including zero-filled sparse regions.
    fn read_data(&self, buffer: &mut [u8]) -> ArchiveResult<usize> {
        let result = unsafe {
            ffi::archive_read_data(
                self.handle(),
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len(),
            )
        };
        if result < 0 {
            Err(ArchiveError::Sys(self.err_code(), self.err_msg()))
        } else {
            Ok(result as usize)
        }
    }

    fn next_header(&mut self) -> Option<&mut ReaderEntry> {
        let res = unsafe { ffi::archive_read_next_header(self.handle(), &mut self.entry().handle) };
        if res == 0 {
            Some(self.entry())
        } else {
            None
        }
    }

    fn read_block(&self) -> ArchiveResult<Option<&[u8]>> {
        let mut buff = ptr::null();
        let mut size = 0;
        let mut offset = 0;

        loop {
            unsafe {
                match ffi::archive_read_data_block(self.handle(), &mut buff, &mut size, &mut offset)
                {
                    ffi::ARCHIVE_EOF => return Ok(None),
                    ffi::ARCHIVE_OK => {
                        // Decompressors can emit empty blocks before the end of an entry.
                        if !buff.is_null() && size > 0 {
                            return Ok(Some(slice::from_raw_parts(buff as *const u8, size)));
                        }
                    }
                    _ => return Err(ArchiveError::Sys(self.err_code(), self.err_msg())),
                }
            }
        }
    }
}

pub struct FileReader {
    handle: *mut ffi::Struct_archive,
    entry: ReaderEntry,
}

unsafe impl Send for FileReader {}

pub struct StreamReader {
    handle: *mut ffi::Struct_archive,
    entry: ReaderEntry,
    _pipe: Box<Pipe>,
}

pub struct Builder {
    handle: *mut ffi::Struct_archive,
    consumed: bool,
}

pub struct ReaderEntry {
    handle: *mut ffi::Struct_archive_entry,
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

struct ReadOnly<T>(T);
impl<T: Read> Read for ReadOnly<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}
impl<T> Seek for ReadOnly<T> {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

struct Pipe {
    reader: Box<dyn ReadSeek>,
    buffer: Vec<u8>,
}

impl Pipe {
    fn new<T: Any + Read + Seek>(src: T, buffer_size: usize) -> Self {
        Pipe {
            reader: Box::new(src),
            buffer: vec![0; buffer_size],
        }
    }

    fn read_bytes(&mut self) -> io::Result<usize> {
        self.reader.read(&mut self.buffer[..])
    }
}

impl FileReader {
    pub fn open<T: AsRef<Path>>(mut builder: Builder, file: T) -> ArchiveResult<Self> {
        builder.check_consumed()?;
        #[cfg(not(windows))]
        let c_file = CString::new(file.as_ref().to_string_lossy().as_bytes()).unwrap();
        #[cfg(windows)]
        let c_file = {
            use std::os::windows::ffi::OsStrExt;
            file.as_ref()
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<u16>>()
        };
        unsafe {
            #[cfg(not(windows))]
            let result =
                ffi::archive_read_open_filename(builder.handle(), c_file.as_ptr(), BLOCK_SIZE);
            #[cfg(windows)]
            let result =
                ffi::archive_read_open_filename_w(builder.handle(), c_file.as_ptr(), BLOCK_SIZE);
            match result {
                ffi::ARCHIVE_OK => {
                    builder.consume();
                    Ok(Self::new(builder.handle()))
                }
                _ => Err(ArchiveError::from(&builder as &dyn Handle)),
            }
        }
    }

    fn new(handle: *mut ffi::Struct_archive) -> Self {
        FileReader {
            handle: handle,
            entry: ReaderEntry::default(),
        }
    }
}

impl Handle for FileReader {
    unsafe fn handle(&self) -> *mut ffi::Struct_archive {
        self.handle
    }
}

impl Reader for FileReader {
    fn entry(&mut self) -> &mut ReaderEntry {
        &mut self.entry
    }
}

impl Drop for FileReader {
    fn drop(&mut self) {
        unsafe {
            ffi::archive_read_free(self.handle());
        }
    }
}

impl StreamReader {
    pub fn open<T: Any + Read>(builder: Builder, src: T) -> ArchiveResult<Self> {
        Self::open_pipe(builder, Pipe::new(ReadOnly(src), 8192), false)
    }

    fn open_pipe(mut builder: Builder, pipe: Pipe, seekable: bool) -> ArchiveResult<Self> {
        let mut pipe = Box::new(pipe);
        unsafe {
            let pipe_ptr: *mut c_void = &mut *pipe as *mut Pipe as *mut c_void;
            if seekable
                && archive_read_set_seek_callback(builder.handle(), Some(stream_seek_callback))
                    != ffi::ARCHIVE_OK
            {
                return Err(ArchiveError::from(&builder as &dyn Handle));
            }
            match archive_read_open2(
                builder.handle(),
                pipe_ptr,
                None,
                Some(stream_read_callback),
                if seekable {
                    Some(stream_skip_callback)
                } else {
                    None
                },
                None,
            ) {
                ffi::ARCHIVE_OK => {
                    let reader = StreamReader {
                        handle: builder.handle(),
                        entry: ReaderEntry::default(),
                        _pipe: pipe,
                    };
                    builder.consume();
                    Ok(reader)
                }
                _ => {
                    let error = ArchiveError::from(&builder as &dyn Handle);
                    ffi::archive_read_free(builder.handle());
                    builder.consume();
                    Err(error)
                }
            }
        }
    }
}

impl Handle for StreamReader {
    unsafe fn handle(&self) -> *mut ffi::Struct_archive {
        self.handle
    }
}

impl Reader for StreamReader {
    fn entry(&mut self) -> &mut ReaderEntry {
        &mut self.entry
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        unsafe {
            ffi::archive_read_free(self.handle());
        }
    }
}

impl Builder {
    pub fn new() -> Self {
        Builder::default()
    }

    pub fn support_seekable_zip(&self) -> ArchiveResult<()> {
        let result = unsafe { archive_read_support_format_zip_seekable(self.handle()) };
        if result == ffi::ARCHIVE_OK {
            Ok(())
        } else {
            Err(ArchiveError::from(self as &dyn Handle))
        }
    }

    pub fn support_compression(&mut self, compression: ReadCompression) -> ArchiveResult<()> {
        let result = match compression {
            ReadCompression::All => unsafe {
                ffi::archive_read_support_compression_all(self.handle)
            },
            ReadCompression::Bzip2 => unsafe {
                ffi::archive_read_support_compression_bzip2(self.handle)
            },
            ReadCompression::Compress => unsafe {
                ffi::archive_read_support_compression_compress(self.handle)
            },
            ReadCompression::Gzip => unsafe {
                ffi::archive_read_support_compression_gzip(self.handle)
            },
            ReadCompression::Lzip => unsafe {
                ffi::archive_read_support_compression_lzip(self.handle)
            },
            ReadCompression::Lzma => unsafe {
                ffi::archive_read_support_compression_lzma(self.handle)
            },
            ReadCompression::None => unsafe {
                ffi::archive_read_support_compression_none(self.handle)
            },
            ReadCompression::Program(prog) => {
                let c_prog = CString::new(prog).unwrap();
                unsafe {
                    ffi::archive_read_support_compression_program(self.handle, c_prog.as_ptr())
                }
            }
            ReadCompression::Rpm => unsafe {
                ffi::archive_read_support_compression_rpm(self.handle)
            },
            ReadCompression::Uu => unsafe { ffi::archive_read_support_compression_uu(self.handle) },
            ReadCompression::Xz => unsafe { ffi::archive_read_support_compression_xz(self.handle) },
        };
        match result {
            ffi::ARCHIVE_OK => Ok(()),
            _ => ArchiveResult::from(self as &dyn Handle),
        }
    }

    pub fn support_filter(&mut self, filter: ReadFilter) -> ArchiveResult<()> {
        let result = match filter {
            ReadFilter::All => unsafe { ffi::archive_read_support_filter_all(self.handle) },
            ReadFilter::Bzip2 => unsafe { ffi::archive_read_support_filter_bzip2(self.handle) },
            ReadFilter::Compress => unsafe {
                ffi::archive_read_support_filter_compress(self.handle)
            },
            ReadFilter::Grzip => unsafe { ffi::archive_read_support_filter_grzip(self.handle) },
            ReadFilter::Gzip => unsafe { ffi::archive_read_support_filter_gzip(self.handle) },
            ReadFilter::Lrzip => unsafe { ffi::archive_read_support_filter_lrzip(self.handle) },
            ReadFilter::Lzip => unsafe { ffi::archive_read_support_filter_lzip(self.handle) },
            ReadFilter::Lzma => unsafe { ffi::archive_read_support_filter_lzma(self.handle) },
            ReadFilter::Lzop => unsafe { ffi::archive_read_support_filter_lzop(self.handle) },
            ReadFilter::None => unsafe { ffi::archive_read_support_filter_none(self.handle) },
            ReadFilter::Program(prog) => {
                let c_prog = CString::new(prog).unwrap();
                unsafe { ffi::archive_read_support_filter_program(self.handle, c_prog.as_ptr()) }
            }
            ReadFilter::ProgramSignature(prog, cb, size) => {
                let c_prog = CString::new(prog).unwrap();
                unsafe {
                    ffi::archive_read_support_filter_program_signature(
                        self.handle,
                        c_prog.as_ptr(),
                        mem::transmute(cb),
                        size,
                    )
                }
            }
            ReadFilter::Rpm => unsafe { ffi::archive_read_support_filter_rpm(self.handle) },
            ReadFilter::Uu => unsafe { ffi::archive_read_support_filter_uu(self.handle) },
            ReadFilter::Xz => unsafe { ffi::archive_read_support_filter_xz(self.handle) },
        };
        match result {
            ffi::ARCHIVE_OK => Ok(()),
            _ => ArchiveResult::from(self as &dyn Handle),
        }
    }

    pub fn support_format(&self, format: ReadFormat) -> ArchiveResult<()> {
        let result = match format {
            ReadFormat::SevenZip => unsafe { ffi::archive_read_support_format_7zip(self.handle()) },
            ReadFormat::All => unsafe { ffi::archive_read_support_format_all(self.handle()) },
            ReadFormat::Ar => unsafe { ffi::archive_read_support_format_ar(self.handle()) },
            ReadFormat::Cab => unsafe { ffi::archive_read_support_format_cab(self.handle()) },
            ReadFormat::Cpio => unsafe { ffi::archive_read_support_format_cpio(self.handle()) },
            ReadFormat::Empty => unsafe { ffi::archive_read_support_format_empty(self.handle()) },
            ReadFormat::Gnutar => unsafe { ffi::archive_read_support_format_gnutar(self.handle()) },
            ReadFormat::Iso9660 => unsafe {
                ffi::archive_read_support_format_iso9660(self.handle())
            },
            ReadFormat::Lha => unsafe { ffi::archive_read_support_format_lha(self.handle()) },
            ReadFormat::Mtree => unsafe { ffi::archive_read_support_format_mtree(self.handle()) },
            ReadFormat::Rar => unsafe { ffi::archive_read_support_format_rar(self.handle()) },
            ReadFormat::Raw => unsafe { ffi::archive_read_support_format_raw(self.handle()) },
            ReadFormat::Tar => unsafe { ffi::archive_read_support_format_tar(self.handle()) },
            ReadFormat::Xar => unsafe { ffi::archive_read_support_format_xar(self.handle()) },
            ReadFormat::Zip => unsafe { ffi::archive_read_support_format_zip(self.handle()) },
        };
        match result {
            ffi::ARCHIVE_OK => Ok(()),
            _ => ArchiveResult::from(self as &dyn Handle),
        }
    }

    pub fn open_file<T: AsRef<Path>>(self, file: T) -> ArchiveResult<FileReader> {
        self.check_consumed()?;
        FileReader::open(self, file)
    }

    pub fn open_stream<T: Any + Read>(self, src: T) -> ArchiveResult<StreamReader> {
        self.check_consumed()?;
        StreamReader::open(self, src)
    }

    /// Open with a seek callback so ZIP uses its central directory (including
    /// ZIP64 sizes and Unix file types) rather than inferring from local headers.
    pub fn open_seekable<T: Any + Read + Seek>(self, src: T) -> ArchiveResult<StreamReader> {
        self.check_consumed()?;
        StreamReader::open_pipe(self, Pipe::new(src, 64 * 1024), true)
    }

    fn check_consumed(&self) -> ArchiveResult<()> {
        if self.consumed {
            Err(ArchiveError::Consumed)
        } else {
            Ok(())
        }
    }

    fn consume(&mut self) {
        self.consumed = true;
    }
}

impl Handle for Builder {
    unsafe fn handle(&self) -> *mut ffi::Struct_archive {
        self.handle
    }
}

impl Drop for Builder {
    fn drop(&mut self) {
        if !self.consumed {
            unsafe {
                ffi::archive_read_free(self.handle);
            }
        }
    }
}

impl Default for Builder {
    fn default() -> Self {
        unsafe {
            let handle = ffi::archive_read_new();
            if handle.is_null() {
                panic!("Allocation error");
            }
            Builder {
                handle: handle,
                consumed: false,
            }
        }
    }
}

impl ReaderEntry {
    pub fn new(handle: *mut ffi::Struct_archive_entry) -> Self {
        ReaderEntry { handle: handle }
    }
}

impl Default for ReaderEntry {
    fn default() -> Self {
        ReaderEntry {
            handle: ptr::null_mut(),
        }
    }
}

impl Entry for ReaderEntry {
    unsafe fn entry(&self) -> *mut ffi::Struct_archive_entry {
        self.handle
    }
}
