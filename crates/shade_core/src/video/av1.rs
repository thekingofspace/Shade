use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_flush, dav1d_get_picture, dav1d_open, dav1d_picture_unref,
    dav1d_send_data,
};

use super::media::{Layout, Matrix, Planes};

const EAGAIN: i32 = 11;

pub struct Av1Decoder {
    context: Option<Dav1dContext>,
    pending: Dav1dData,
}

unsafe impl Send for Av1Decoder {}

pub struct Picture {
    inner: Dav1dPicture,
}

unsafe impl Send for Picture {}

pub enum Sent {
    Consumed,
    Full,
}

impl Av1Decoder {
    pub fn new(threads: usize) -> Result<Self, String> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        let mut settings = unsafe {
            dav1d_default_settings(NonNull::new_unchecked(settings.as_mut_ptr()));
            settings.assume_init()
        };
        settings.n_threads = threads.clamp(1, 64) as i32;
        settings.max_frame_delay = 0;
        settings.apply_grain = 1;
        let mut context: Option<Dav1dContext> = None;
        let result = unsafe { dav1d_open(Some(NonNull::from(&mut context)), Some(NonNull::from(&mut settings))) };
        if result.0 != 0 || context.is_none() {
            return Err(format!("could not start the AV1 decoder ({})", result.0));
        }
        Ok(Self { context, pending: Dav1dData::default() })
    }

    pub fn has_pending(&self) -> bool {
        self.pending.sz > 0
    }

    pub fn queue(&mut self, packet: &[u8], timestamp: i64) -> Result<(), String> {
        self.discard_pending();
        if packet.is_empty() {
            return Ok(());
        }
        let buffer = unsafe { dav1d_data_create(Some(NonNull::from(&mut self.pending)), packet.len()) };
        if buffer.is_null() {
            return Err(String::from("the AV1 decoder ran out of memory"));
        }
        unsafe { std::ptr::copy_nonoverlapping(packet.as_ptr(), buffer, packet.len()) };
        self.pending.m.timestamp = timestamp;
        Ok(())
    }

    pub fn send(&mut self) -> Result<Sent, String> {
        if self.pending.sz == 0 {
            return Ok(Sent::Consumed);
        }
        let result = unsafe { dav1d_send_data(self.context_handle(), Some(NonNull::from(&mut self.pending))) };
        match result.0 {
            0 if self.pending.sz == 0 => Ok(Sent::Consumed),
            0 => Ok(Sent::Full),
            code if code == -EAGAIN => Ok(Sent::Full),
            code => {
                self.discard_pending();
                Err(format!("the AV1 decoder rejected a packet ({code})"))
            }
        }
    }

    pub fn picture(&mut self) -> Result<Option<Picture>, String> {
        let mut inner = Dav1dPicture::default();
        let result = unsafe { dav1d_get_picture(self.context_handle(), Some(NonNull::from(&mut inner))) };
        match result.0 {
            0 => Ok(Some(Picture { inner })),
            code if code == -EAGAIN => Ok(None),
            code => Err(format!("the AV1 decoder failed ({code})")),
        }
    }

    pub fn flush(&mut self) {
        self.discard_pending();
        if let Some(context) = self.context_handle() {
            unsafe { dav1d_flush(context) };
        }
    }

    fn discard_pending(&mut self) {
        if self.pending.sz > 0 || self.pending.r#ref.is_some() {
            unsafe { dav1d_data_unref(Some(NonNull::from(&mut self.pending))) };
        }
        self.pending = Dav1dData::default();
    }

    fn context_handle(&self) -> Option<Dav1dContext> {
        self.context
    }
}

impl Drop for Av1Decoder {
    fn drop(&mut self) {
        self.discard_pending();
        if self.context.is_some() {
            unsafe { dav1d_close(Some(NonNull::from(&mut self.context))) };
        }
    }
}

impl Picture {
    pub fn timestamp(&self) -> i64 {
        self.inner.m.timestamp
    }

    pub fn size(&self) -> (u32, u32) {
        (self.inner.p.w.max(0) as u32, self.inner.p.h.max(0) as u32)
    }

    pub fn planes(&self) -> Option<Planes<'_>> {
        let width = self.inner.p.w.max(0) as usize;
        let height = self.inner.p.h.max(0) as usize;
        let layout = match self.inner.p.layout {
            0 => Layout::I400,
            1 => Layout::I420,
            2 => Layout::I422,
            3 => Layout::I444,
            _ => return None,
        };
        let bits = self.inner.p.bpc.clamp(8, 16) as u32;
        let bytes = if bits > 8 { 2 } else { 1 };
        let luma_stride = usize::try_from(self.inner.stride[0]).ok()?;
        let chroma_stride = usize::try_from(self.inner.stride[1]).ok()?;
        if width == 0 || height == 0 || luma_stride < width * bytes {
            return None;
        }
        let (chroma_width, chroma_height) = layout.chroma_size(width, height);
        let plane = |index: usize, stride: usize, rows: usize, columns: usize| -> Option<&[u8]> {
            let pointer = self.inner.data[index]?.as_ptr() as *const u8;
            let length = stride * rows.saturating_sub(1) + columns * bytes;
            Some(unsafe { std::slice::from_raw_parts(pointer, length) })
        };
        let luma = plane(0, luma_stride, height, width)?;
        let (blue, red) = if layout == Layout::I400 {
            (&[][..], &[][..])
        } else {
            if chroma_stride < chroma_width * bytes {
                return None;
            }
            (plane(1, chroma_stride, chroma_height, chroma_width)?, plane(2, chroma_stride, chroma_height, chroma_width)?)
        };
        let (matrix, full_range) = match self.inner.seq_hdr {
            Some(header) => {
                let header = unsafe { header.as_ref() };
                (Matrix::from_av1(header.mtrx), header.color_range != 0)
            }
            None => (Matrix::from_av1(2), false),
        };
        Some(Planes { width, height, layout, bits, luma, blue, red, luma_stride, chroma_stride, matrix, full_range })
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut self.inner))) };
    }
}
