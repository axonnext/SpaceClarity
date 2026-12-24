//! Windows' own compression for single files. A file keeps its name, dates and
//! contents, and Windows unpacks what a program reads. LZNT1 is the standard
//! compression of NTFS, which also takes in what programs write. The newer
//! methods are the ones of `compact /exe`: they save more, but Windows stores
//! the whole file as before once a program changes it.
use std::{fs::File, io, path::Path};

/// The ways to compress a file, by how much they usually save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Method {
    Lznt1,
    Xpress4k,
    Xpress8k,
    #[default]
    Xpress16k,
    Lzx,
}

impl Method {
    pub(crate) const ALL: [Self; 5] = [
        Self::Lznt1,
        Self::Xpress4k,
        Self::Xpress8k,
        Self::Xpress16k,
        Self::Lzx,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Lznt1 => "LZNT1",
            Self::Xpress4k => "XPRESS4K",
            Self::Xpress8k => "XPRESS8K",
            Self::Xpress16k => "XPRESS16K",
            Self::Lzx => "LZX",
        }
    }

    /// Each piece of a file of this size is compressed on its own.
    pub(crate) fn piece(self) -> usize {
        match self {
            Self::Lznt1 => 64 << 10,
            Self::Xpress4k => 4 << 10,
            Self::Xpress8k => 8 << 10,
            Self::Xpress16k => 16 << 10,
            Self::Lzx => 32 << 10,
        }
    }
}

/// How a file is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    Plain,
    /// Compressed with LZNT1. Only a program that may write to the file can
    /// change that.
    Standard,
    /// Compressed with one of the newer methods.
    Packed,
    /// In another way that is best left alone, such as encrypted or with
    /// parts left out.
    Special,
}

/// What the engine asks of Windows. Tests answer in its place.
pub(crate) trait Packer: Sync {
    /// How a file is stored, and how much of the drive its contents take up.
    fn stored(&self, file: &File) -> io::Result<(Stored, u64)>;
    /// Compress a file. `false` if it wouldn't get any smaller.
    fn pack(&self, file: &File, method: Method) -> io::Result<bool>;
    /// Store a file that is compressed this way as it was before.
    fn unpack(&self, file: &File, stored: Stored) -> io::Result<()>;
    /// How much of the drive a piece of a file would take up.
    fn measure(&self, piece: &[u8], method: Method) -> Option<usize>;
}

pub(crate) struct Windows;

/// The methods that work on the drive that holds this folder.
#[cfg(not(windows))]
pub(crate) fn methods(_: &Path) -> &'static [Method] {
    &[]
}

#[cfg(not(windows))]
impl Packer for Windows {
    fn stored(&self, _: &File) -> io::Result<(Stored, u64)> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn pack(&self, _: &File, _: Method) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn unpack(&self, _: &File, _: Stored) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn measure(&self, piece: &[u8], method: Method) -> Option<usize> {
        match method {
            Method::Lznt1 => Some(super::estimate::lznt1(piece)),
            Method::Lzx => Some(super::estimate::lzx(piece)),
            _ => None,
        }
    }
}

#[cfg(windows)]
pub(crate) use native::methods;

#[cfg(windows)]
mod native {
    use super::{super::estimate, *};
    use std::{
        ffi::c_void,
        mem::{size_of, size_of_val},
        os::windows::{fs::MetadataExt, io::AsRawHandle},
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_COMPRESSION_NOT_BENEFICIAL, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_FUNCTION,
            ERROR_OBJECT_NOT_EXTERNALLY_BACKED, FILETIME, GetLastError,
        },
        Storage::{
            Compression::{
                COMPRESS_ALGORITHM_XPRESS_HUFF, COMPRESS_RAW, COMPRESSOR_HANDLE, CloseCompressor,
                Compress, CreateCompressor,
            },
            FileSystem::{
                COMPRESSION_FORMAT, COMPRESSION_FORMAT_LZNT1, COMPRESSION_FORMAT_NONE,
                FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_SPARSE_FILE,
                FILE_COMPRESSION_INFO, FILE_PROVIDER_COMPRESSION_LZX,
                FILE_PROVIDER_COMPRESSION_XPRESS4K, FILE_PROVIDER_COMPRESSION_XPRESS8K,
                FILE_PROVIDER_COMPRESSION_XPRESS16K, FileCompressionInfo,
                GetFileInformationByHandleEx, GetVolumeInformationW, SetFileTime,
                WOF_PROVIDER_FILE,
            },
        },
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                FILE_PROVIDER_CURRENT_VERSION, FILE_PROVIDER_EXTERNAL_INFO_V1,
                FSCTL_DELETE_EXTERNAL_BACKING, FSCTL_GET_EXTERNAL_BACKING, FSCTL_SET_COMPRESSION,
                FSCTL_SET_EXTERNAL_BACKING, WOF_CURRENT_VERSION, WOF_EXTERNAL_INFO,
            },
            SystemServices::FILE_FILE_COMPRESSION,
        },
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Backing {
        wof: WOF_EXTERNAL_INFO,
        file: FILE_PROVIDER_EXTERNAL_INFO_V1,
    }

    /// Only NTFS drives can store files this way. LZNT1 also needs clusters
    /// of 4 KiB at the most, which the drive tells itself.
    pub(crate) fn methods(folder: &Path) -> &'static [Method] {
        let Some(letter) = crate::Core::planner::letter(folder) else {
            return &[];
        };
        let root = [letter as u16, b':'.into(), b'\\'.into(), 0];
        let mut name = [0u16; 16];
        let mut flags = 0;
        // SAFETY: the root ends with a zero and the buffer has the length given.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                &mut flags,
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        if ok == 0 || String::from_utf16_lossy(&name).trim_end_matches('\0') != "NTFS" {
            &[]
        } else if flags & FILE_FILE_COMPRESSION != 0 {
            &Method::ALL
        } else {
            &Method::ALL[1..]
        }
    }

    /// Ask the file system about this file, or for something to be done to it.
    fn control<T>(
        file: &File,
        code: u32,
        input: Option<&T>,
        output: Option<&mut Backing>,
    ) -> io::Result<()> {
        let (input, length) = input.map_or((null(), 0), |input| {
            ((input as *const T).cast::<c_void>(), size_of::<T>() as u32)
        });
        let (output, room) = output.map_or((null_mut(), 0), |output| {
            let room = size_of_val(output) as u32;
            ((output as *mut Backing).cast::<c_void>(), room)
        });
        let mut returned = 0;
        // SAFETY: the handle stays open for the length of this synchronous
        // call, and both buffers are as long as stated.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                code,
                input,
                length,
                output,
                room,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn is(error: &io::Error, code: u32) -> bool {
        error.raw_os_error() == Some(code as i32)
    }

    /// What is done through this handle no longer changes the file's dates.
    fn keep_dates(file: &File) {
        let never = FILETIME {
            dwLowDateTime: u32::MAX,
            dwHighDateTime: u32::MAX,
        };
        // SAFETY: the handle is open and the two times outlive the call. If
        // Windows declines, the file is still compressed correctly.
        unsafe { SetFileTime(file.as_raw_handle(), null(), &never, &never) };
    }

    impl Packer for Windows {
        fn stored(&self, file: &File) -> io::Result<(Stored, u64)> {
            let mut info = FILE_COMPRESSION_INFO::default();
            // SAFETY: the open handle and the output match FileCompressionInfo.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileCompressionInfo,
                    (&mut info as *mut FILE_COMPRESSION_INFO).cast(),
                    size_of::<FILE_COMPRESSION_INFO>() as u32,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let bytes = u64::try_from(info.CompressedFileSize).map_err(io::Error::other)?;
            let mut backing = Backing::default();
            let answer = control(
                file,
                FSCTL_GET_EXTERNAL_BACKING,
                None::<&()>,
                Some(&mut backing),
            );
            let state = match answer {
                Ok(()) if backing.wof.Provider == WOF_PROVIDER_FILE => Stored::Packed,
                Ok(()) => Stored::Special,
                // The part of Windows that knows the newer methods isn't on
                // every drive, and then no file is compressed with them.
                Err(e)
                    if is(&e, ERROR_OBJECT_NOT_EXTERNALLY_BACKED)
                        || is(&e, ERROR_INVALID_FUNCTION) =>
                {
                    let attributes = file.metadata()?.file_attributes();
                    let has = |attribute| attributes & attribute != 0;
                    if has(FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_ENCRYPTED) {
                        Stored::Special
                    } else if has(FILE_ATTRIBUTE_COMPRESSED) {
                        Stored::Standard
                    } else {
                        Stored::Plain
                    }
                }
                Err(e) => return Err(e),
            };
            Ok((state, bytes))
        }

        fn pack(&self, file: &File, method: Method) -> io::Result<bool> {
            keep_dates(file);
            let algorithm = match method {
                Method::Lznt1 => {
                    return set_standard(file, COMPRESSION_FORMAT_LZNT1).map(|()| true);
                }
                Method::Xpress4k => FILE_PROVIDER_COMPRESSION_XPRESS4K,
                Method::Xpress8k => FILE_PROVIDER_COMPRESSION_XPRESS8K,
                Method::Xpress16k => FILE_PROVIDER_COMPRESSION_XPRESS16K,
                Method::Lzx => FILE_PROVIDER_COMPRESSION_LZX,
            };
            let backing = Backing {
                wof: WOF_EXTERNAL_INFO {
                    Version: WOF_CURRENT_VERSION,
                    Provider: WOF_PROVIDER_FILE,
                },
                file: FILE_PROVIDER_EXTERNAL_INFO_V1 {
                    Version: FILE_PROVIDER_CURRENT_VERSION,
                    Algorithm: algorithm,
                    Flags: 0,
                },
            };
            match control(file, FSCTL_SET_EXTERNAL_BACKING, Some(&backing), None) {
                Ok(()) => Ok(true),
                Err(e) if is(&e, ERROR_COMPRESSION_NOT_BENEFICIAL) => Ok(false),
                Err(e) => Err(e),
            }
        }

        fn unpack(&self, file: &File, stored: Stored) -> io::Result<()> {
            keep_dates(file);
            if stored == Stored::Standard {
                return set_standard(file, COMPRESSION_FORMAT_NONE);
            }
            match control(file, FSCTL_DELETE_EXTERNAL_BACKING, None::<&()>, None) {
                Err(e) if is(&e, ERROR_OBJECT_NOT_EXTERNALLY_BACKED) => Ok(()),
                result => result,
            }
        }

        fn measure(&self, piece: &[u8], method: Method) -> Option<usize> {
            match method {
                Method::Lznt1 => Some(estimate::lznt1(piece)),
                Method::Lzx => Some(estimate::lzx(piece)),
                _ => {
                    let compressor = Compressor::new()?;
                    let parts = piece.chunks(method.piece());
                    parts.map(|part| compressor.size(part)).sum()
                }
            }
        }
    }

    /// Have NTFS compress the file, or no longer.
    fn set_standard(file: &File, format: COMPRESSION_FORMAT) -> io::Result<()> {
        control(file, FSCTL_SET_COMPRESSION, Some(&format), None)
    }

    /// Windows' XPRESS compressor, for pieces of up to 64 KiB.
    struct Compressor(COMPRESSOR_HANDLE);

    impl Compressor {
        fn new() -> Option<Self> {
            let mut handle = null_mut();
            // SAFETY: Windows fills in the handle, which is closed on drop.
            let ok = unsafe {
                CreateCompressor(
                    COMPRESS_ALGORITHM_XPRESS_HUFF | COMPRESS_RAW,
                    null(),
                    &mut handle,
                )
            };
            (ok != 0).then_some(Self(handle))
        }

        fn size(&self, piece: &[u8]) -> Option<usize> {
            let mut output = vec![0u8; piece.len()];
            let mut length = 0;
            // SAFETY: both buffers are valid for the lengths given.
            let ok = unsafe {
                Compress(
                    self.0,
                    piece.as_ptr().cast(),
                    piece.len(),
                    output.as_mut_ptr().cast(),
                    output.len(),
                    &mut length,
                )
            };
            if ok != 0 {
                return Some(length.min(piece.len()));
            }
            // If it doesn't get smaller, it's stored as it is.
            // SAFETY: this only reads the error of the call above.
            let error = unsafe { GetLastError() };
            (error == ERROR_INSUFFICIENT_BUFFER).then_some(piece.len())
        }
    }

    impl Drop for Compressor {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateCompressor and isn't used again.
            unsafe { CloseCompressor(self.0) };
        }
    }
}
