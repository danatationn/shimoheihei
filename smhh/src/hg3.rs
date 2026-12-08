use flate2::read::ZlibDecoder;
use image::{self, Rgb, Rgba};
use std::{
    fmt,
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
};
use thiserror::Error;

use crate::crypt::{BitReader, unpack_value};

// Harvard Grapics 3

pub struct Hg3 {
    pub version: u8,
    pub frames: Vec<Hg3Frame>,
}

#[derive(Error, Debug)]
pub enum Hg3Error {
    #[error("Io error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Invalid file signature!")]
    InvalidSignature(),
    #[error("Frame error: {0}")]
    FrameError(#[from] Hg3FrameError),
    #[error("Tag error: {0}")]
    TagError(#[from] Hg3TagError),
}

impl Hg3 {
    pub fn from_path<P: AsRef<Path>>(path: &P) -> Result<Self, Hg3Error> {
        let mut file = File::open(path)?;

        Self::from_reader(&mut file)
    }

    pub fn from_reader<R: Read + Seek>(reader: &mut R) -> Result<Self, Hg3Error> {
        let mut magic = [0u8; 4];
        reader.read_exact(&mut magic)?;
        if !magic.starts_with(b"HG-3") {
            return Err(Hg3Error::InvalidSignature());
        }

        reader.seek(SeekFrom::Start(4 * 2))?;

        let mut version_pair = [0u8; 2];
        reader.read_exact(&mut version_pair)?;
        let version = version_pair[0] * 10 + version_pair[1];

        let mut pos = 4 * 3;
        let mut frames = Vec::new();
        loop {
            let frame = Hg3Frame::from(reader, pos)?;
            pos += frame.next_pos as u64;
            let next_pos = frame.next_pos;
            frames.push(frame);
            if next_pos == 0 {
                break;
            }
        }

        reader.seek(SeekFrom::Start(0))?;

        Ok(Hg3 { version, frames })
    }
}

impl fmt::Debug for Hg3 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Hg3 {{")?;

        if self.frames.len() == 1 {
            write!(f, "1 frame")?;
        } else {
            write!(f, "{} frames", self.frames.len())?;
        }

        write!(f, "}}")
    }
}

pub struct Hg3Frame {
    pub next_pos: u32,
    pub id: u32,
    pub tags: Vec<Hg3Tag>,
}

#[derive(Error, Debug)]
pub enum Hg3FrameError {
    #[error("Io error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("The image info was not read first!")]
    UnexpectedTagAtStart(),
    #[error("Nor CG page type or image mode were read last!")]
    UnexpectedTagAtEnd(),
    #[error("Tag error: {0}")]
    TagError(#[from] Hg3TagError),
}

impl Hg3Frame {
    pub fn from<R: Read + Seek>(reader: &mut R, pos: u64) -> Result<Self, Hg3FrameError> {
        reader.seek(SeekFrom::Start(pos))?;
        let next_pos = reader.read_le::<u32>()?;
        let id = reader.read_le::<u32>()?;
        let mut tags: Vec<Hg3Tag> = Vec::new();

        loop {
            let curr_offset = reader.stream_position()?;
            let mut name_bytes = [0u8; 8];
            reader.read_exact(&mut name_bytes)?;
            let next_offset = reader.read_le::<u32>()?;
            let length = reader.read_le::<u32>()?;
            let tag = Hg3Tag::from(reader, name_bytes, length)?;
            tags.push(tag);

            if next_offset == 0 {
                match tags.last() {
                    Some(Hg3Tag::CpType(_)) => break,
                    Some(Hg3Tag::ImgMode(_)) => break,
                    _ => return Err(Hg3FrameError::UnexpectedTagAtEnd()),
                }
            }
            if tags.len() == 1 {
                match tags.first() {
                    Some(Hg3Tag::StdInfo(_)) => continue,
                    _ => return Err(Hg3FrameError::UnexpectedTagAtStart()),
                }
            }

            reader.seek(SeekFrom::Start(curr_offset + next_offset as u64))?;
        }

        reader.seek(SeekFrom::Start(0))?;

        Ok(Hg3Frame { next_pos, id, tags })
    }
}

impl fmt::Display for Hg3Frame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Frame ID: {}, {} tags", self.id, self.tags.len())?;

        Ok(())
    }
}

impl fmt::Debug for Hg3Frame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Hg3Frame")
            .field("next_pos", &self.next_pos)
            .field("id", &self.id)
            .field("tag_count", &self.tags.len())
            .finish()
    }
}

#[derive(Error, Debug)]
pub enum Hg3TagError {
    #[error("Io error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Image error: {0}")]
    ImageError(#[from] image::ImageError),

    #[error("Unknown tag type: {0}")]
    UnknownType(String),
    #[error("Invalid Elias Gamma data: {0}")]
    InvalidGamma(String),
    #[error("Invalid RLE data")]
    InvalidRle(),
    #[error("Invalid Delta data: {0}")]
    InvalidDelta(String),
}

pub enum Hg3Tag {
    StdInfo(StdInfoTag),
    Img(ImgTag),
    ImgJpg(ImgJpgTag),
    ImgAl(ImgAlTag),
    // ImgJpa(),  will implement when i actually find an image with jpa
    ImgWbp(ImgWbpTag),
    Ats(AtsTag),
    CpType(CpTypeTag),
    ImgMode(ImgModeTag),
}

impl Hg3Tag {
    pub fn from<R: Read + Seek>(reader: &mut R, name_bytes: [u8; 8], length: u32) -> Result<Self, Hg3TagError> {
        let name: String = name_bytes.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();

        // TODO make this cleaner
        if name.starts_with("img") && !name.starts_with("img_") && !name.starts_with("imgmode") {
            return Ok(Self::Img(ImgTag::parse(reader, length)?));
        }
        if name.starts_with("ats") {
            return Ok(Self::Ats(AtsTag::parse(reader)?));
        }

        match name.as_str() {
            "stdinfo" => Ok(Self::StdInfo(StdInfoTag::parse(reader)?)),
            "img_jpg" => Ok(Self::ImgJpg(ImgJpgTag::parse(reader, length)?)),
            "img_al" => Ok(Self::ImgAl(ImgAlTag::parse(reader)?)),
            // "img_jpa" => Ok(Self::ImgJpa()),
            "img_wbp" => Ok(Self::ImgWbp(ImgWbpTag::parse(reader, length)?)),
            "cptype" => Ok(Self::CpType(CpTypeTag::parse(reader)?)),
            "imgmode" => Ok(Self::ImgMode(ImgModeTag::parse(reader)?)),
            _ => Err(Hg3TagError::UnknownType(
                String::from_utf8_lossy(&name_bytes).to_string(),
            )),
        }
    }
}

impl fmt::Display for Hg3Tag {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Hg3Tag::StdInfo(std_info_tag) => write!(
                f,
                "Info: {}x{}, {}bit",
                std_info_tag.width, std_info_tag.height, std_info_tag.bit_depth
            ),
            Hg3Tag::Img(img_tag) => write!(
                f,
                "Image: {} bytes compressed, {} bytes uncompressed",
                img_tag.compressed_data_length + img_tag.compressed_cmd_length,
                img_tag.decompressed_data_length + img_tag.decompressed_cmd_length
            ),
            Hg3Tag::ImgJpg(img_jpg_tag) => write!(f, "JPEG image: {} bytes", img_jpg_tag.length),
            Hg3Tag::ImgAl(img_al_tag) => write!(
                f,
                "Alpha mask: {} bytes compressed, {} bytes uncompressed",
                img_al_tag.compressed_length, img_al_tag.decompressed_length
            ),
            Hg3Tag::ImgWbp(img_wbp_tag) => write!(f, "WebP image: {} bytes", img_wbp_tag.length),
            Hg3Tag::Ats(ats_tag) => write!(
                f,
                "Attribute info: {}x{}, {}w {}h",
                ats_tag.x, ats_tag.y, ats_tag.width, ats_tag.height
            ),
            Hg3Tag::CpType(cp_type_tag) => write!(f, "CG page type: {}", cp_type_tag.cp_type),
            Hg3Tag::ImgMode(img_mode_tag) => write!(f, "Image mode: {}", img_mode_tag.mode),
        }
    }
}

// impl fmt::Debug for Hg3Tag {
// fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
//
// }
// }

pub struct StdInfoTag {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub total_width: u32,
    pub total_height: u32,
    pub is_transparent: bool,
    pub base_x: i32,
    pub base_y: i32,
}

impl StdInfoTag {
    fn parse<R: Read>(reader: &mut R) -> Result<Self, Hg3TagError> {
        Ok(Self {
            width: reader.read_le::<u32>()?,
            height: reader.read_le::<u32>()?,
            bit_depth: reader.read_le::<u32>()?,
            offset_x: reader.read_le::<i32>()?,
            offset_y: reader.read_le::<i32>()?,
            total_width: reader.read_le::<u32>()?,
            total_height: reader.read_le::<u32>()?,
            is_transparent: reader.read_le::<u32>()? != 0,
            base_x: reader.read_le::<i32>()?,
            base_y: reader.read_le::<i32>()?,
        })
    }
}

pub struct ImgTag {
    pub slice_start: u32,
    pub slice_length: u32,
    pub compressed_data_length: u32,
    pub decompressed_data_length: u32,
    pub compressed_cmd_length: u32,
    pub decompressed_cmd_length: u32,
    pub data_pos: u64,
}

impl ImgTag {
    fn parse<R: Read + Seek>(reader: &mut R, length: u32) -> Result<Self, Hg3TagError> {
        let pos = reader.stream_position()?;
        let slice_start = reader.read_le::<u32>()?;
        let slice_length = reader.read_le::<u32>()?;
        let compressed_data_length = reader.read_le::<u32>()?;
        let decompressed_data_length = reader.read_le::<u32>()?;
        let compressed_cmd_length = reader.read_le::<u32>()?;
        let decompressed_cmd_length = reader.read_le::<u32>()?;
        reader.seek(SeekFrom::Start(pos + length as u64))?;

        Ok(Self {
            slice_start,
            slice_length,
            compressed_data_length,
            decompressed_data_length,
            compressed_cmd_length,
            decompressed_cmd_length,
            data_pos: pos + 4 * 6,
        })
    }

    pub fn read_raw<R: Read + Seek>(&self, reader: &mut R, std_info_tag: &StdInfoTag) -> Result<Vec<u8>, Hg3TagError> {
        reader.seek(SeekFrom::Start(self.data_pos))?;
        let mut inflated_data_buf = vec![0u8; self.compressed_data_length as usize];
        reader.read_exact(&mut inflated_data_buf)?;
        let mut inflated_cmd_buf = vec![0u8; self.compressed_cmd_length as usize];
        reader.read_exact(&mut inflated_cmd_buf)?;

        let mut data_buf = vec![0u8; self.decompressed_data_length as usize];
        let mut cmd_buf = vec![0u8; self.decompressed_cmd_length as usize];
        let mut decoder = ZlibDecoder::new(&inflated_data_buf[..]);
        decoder.read_exact(&mut data_buf)?;
        decoder.reset(&inflated_cmd_buf[..]);
        decoder.read_exact(&mut cmd_buf)?;

        let unrle_buf = self.unrle_data(&cmd_buf, &data_buf)?;
        let delta_filter_buf = self.delta_filter(
            &unrle_buf,
            std_info_tag.width,
            std_info_tag.height,
            std_info_tag.bit_depth,
        )?;

        Ok(delta_filter_buf)
    }

    pub fn convert<R: Read + Seek>(
        &self,
        reader: &mut R,
        std_info_tag: &StdInfoTag,
        format: image::ImageFormat,
    ) -> Result<Vec<u8>, Hg3TagError> {
        let raw_data = self.read_raw(reader, std_info_tag)?;
        let mut data = Cursor::new(Vec::new());

        // the only time the image is the right side up, is when it's the boot menu image (???)
        if std_info_tag.bit_depth == 24 {
            let img_buffer =
                image::ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(std_info_tag.width, std_info_tag.height, raw_data)
                    .unwrap();
            let img = image::DynamicImage::ImageRgb8(img_buffer).flipv();
            img.write_to(&mut data, format)?;
        } else {
            let img_buffer =
                image::ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(std_info_tag.width, std_info_tag.height, raw_data)
                    .unwrap();
            let img = image::DynamicImage::ImageRgba8(img_buffer).flipv();
            img.write_to(&mut data, format)?;
        }

        Ok(data.into_inner())
    }

    fn unrle_data(&self, cmd_buf: &[u8], data_buf: &[u8]) -> Result<Vec<u8>, Hg3TagError> {
        let mut bit_reader = BitReader::new(cmd_buf);
        let mut copy_flag = bit_reader.read_bit();
        let Some(buf_length) = bit_reader.read_elias_gamma() else {
            return Err(Hg3TagError::InvalidGamma(
                "Couldn't read buffer length (invalid Elias Gamma)".to_string(),
            ));
        };
        if buf_length == 0 {
            return Err(Hg3TagError::InvalidGamma("Buffer length is 0".to_string()));
        }

        let mut buf = Vec::with_capacity(buf_length);
        let mut data_pos = 0;
        let mut data_left = data_buf.len();
        let mut buf_left = buf_length;

        while buf_left > 0 {
            let Some(chunk_length) = bit_reader.read_elias_gamma() else {
                return Err(Hg3TagError::InvalidGamma(
                    "Couldn't read chunk length (invalid Elias Gamma)".to_string(),
                ));
            };
            if chunk_length == 0 {
                return Err(Hg3TagError::InvalidGamma("Chunk length is 0".to_string()));
            }
            if chunk_length > buf_left {
                return Err(Hg3TagError::InvalidRle());
            }

            if copy_flag {
                if chunk_length > data_left {
                    return Err(Hg3TagError::InvalidRle());
                }
                buf.extend_from_slice(&data_buf[data_pos..data_pos + chunk_length]);
                data_pos += chunk_length;
                data_left -= chunk_length;
            } else {
                buf.resize(buf.len() + chunk_length, 0);
            }
            buf_left -= chunk_length;
            copy_flag = !copy_flag;
        }
        if buf.len() != (buf.len() / 4) * 4 {
            return Err(Hg3TagError::InvalidRle());
        }

        Ok(buf)
    }

    fn delta_filter(&self, unrle_buf: &[u8], width: u32, height: u32, bit_depth: u32) -> Result<Vec<u8>, Hg3TagError> {
        let sect_length = unrle_buf.len() / 4;
        let sect1 = &unrle_buf[0..sect_length];
        let sect2 = &unrle_buf[sect_length..sect_length * 2];
        let sect3 = &unrle_buf[sect_length * 2..sect_length * 3];
        let sect4 = &unrle_buf[sect_length * 3..sect_length * 4];

        // not part of harvard graphics . cs2 folks just wanted it to be obfuscated
        let mut table1 = [0u32; 256];
        let mut table2 = [0u32; 256];
        let mut table3 = [0u32; 256];
        let mut table4 = [0u32; 256];
        for i in 0..256 {
            let mut value = (i as u32) & 0b11000000_u32;
            value <<= 6;
            value |= (i as u32) & 0b00110000;
            value <<= 6;
            value |= (i as u32) & 0b00001100;
            value <<= 6;
            value |= (i as u32) & 0b00000011;

            table4[i] = value;
            table3[i] = value << 2;
            table2[i] = value << 4;
            table1[i] = value << 6;
        }

        let depth_bytes = bit_depth / 8;
        let stride = depth_bytes * width;
        let buf_length = (stride * height) as usize;
        let mut buf = vec![0u8; buf_length];

        let pixel_length = (width * height) as usize;
        let max_pixels = sect_length.min(pixel_length);

        let mut out_pos = 0;
        for i in 0..max_pixels {
            if out_pos + depth_bytes as usize > buf.len() {
                return Err(Hg3TagError::InvalidDelta("Buffer overflow".to_string()));
            }
            // restores the original packed color values
            let value = table1[sect1[i] as usize]
                | table2[sect2[i] as usize]
                | table3[sect3[i] as usize]
                | table4[sect4[i] as usize];

            // in case image is 24bit
            buf[out_pos] = unpack_value(value as u8);
            buf[out_pos + 1] = unpack_value((value >> 8) as u8);
            buf[out_pos + 2] = unpack_value((value >> 16) as u8);
            buf[out_pos + 3] = unpack_value((value >> 24) as u8);

            out_pos += 4;
        }

        // delta decompression
        // horizontal decoding
        for x in depth_bytes..stride {
            let x = x as usize;
            if x >= buf.len() {
                return Err(Hg3TagError::InvalidDelta(
                    "Buffer overflow caused by image row".to_string(),
                ));
            }
            buf[x] = buf[x].wrapping_add(buf[x - depth_bytes as usize]);
        }

        // vertical decoding
        for y in 1..height {
            let line_start = y * stride;
            let prev_start = (y - 1) * stride;

            if (line_start + stride) as usize > buf.len() {
                return Err(Hg3TagError::InvalidDelta(
                    "Buffer overflow caused by image rows".to_string(),
                ));
            }

            for x in 0..stride {
                buf[(line_start + x) as usize] =
                    buf[(line_start + x) as usize].wrapping_add(buf[(prev_start + x) as usize]);
            }
        }

        // BGRa to RGBa
        for i in (0..buf.len()).step_by(depth_bytes as usize) {
            buf.swap(i, i + 2);
        }

        Ok(buf)
    }
}

pub struct ImgJpgTag {
    pub length: u32,
    pub data_pos: u64,
}

impl ImgJpgTag {
    fn parse<R: Read + Seek>(reader: &mut R, length: u32) -> Result<Self, Hg3TagError> {
        let data_pos = reader.stream_position()?;
        reader.seek_relative(length as i64)?;
        Ok(Self { length, data_pos })
    }

    pub fn read<R: Read + Seek>(
        &self,
        reader: &mut R,
        image_format: image::ImageFormat,
    ) -> Result<Vec<u8>, Hg3TagError> {
        // Even though it's a JPEG, it's also in BGR so we can't reencode in RGB and have it be lossless :shrug:
        // This is where you just need to accept your fate
        reader.seek(SeekFrom::Start(self.data_pos))?;
        let mut buf = vec![0u8; self.length as usize];
        reader.read_exact(&mut buf)?;

        let mut jpg = image::load_from_memory_with_format(&buf, image::ImageFormat::Jpeg)?.into_rgb8();
        for pixel in jpg.pixels_mut() {
            // Swap red channel with blue
            pixel.0.swap(0, 2);
        }

        let mut img = Cursor::new(Vec::new());
        jpg.write_to(&mut img, image_format)?;

        Ok(img.into_inner())
    }
}

pub struct ImgAlTag {
    pub compressed_length: u32,
    pub decompressed_length: u32,
    pub data_pos: u64,
}

impl ImgAlTag {
    fn parse<R: Read + Seek>(reader: &mut R) -> Result<Self, Hg3TagError> {
        let pos = reader.stream_position()?;
        let compressed_length = reader.read_le::<u32>()?;
        let decompressed_length = reader.read_le::<u32>()?;
        reader.seek(SeekFrom::Start(pos + 4 * 2 + compressed_length as u64))?;

        Ok(Self {
            compressed_length,
            decompressed_length,
            data_pos: pos + 4 * 2,
        })
    }

    pub fn read_extract<R: Read + Seek>(&self, reader: &mut R) -> Result<Vec<u8>, Hg3TagError> {
        let compressed_data = self.read(reader)?;
        let mut decoder = flate2::read::ZlibDecoder::new(&compressed_data[..]);
        let mut data = Vec::new();
        decoder.read_to_end(&mut data)?;
        Ok(data)
    }

    pub fn read<R: Read + Seek>(&self, reader: &mut R) -> Result<Vec<u8>, Hg3TagError> {
        reader.seek(SeekFrom::Start(self.data_pos))?;
        let mut buf = vec![0u8; self.compressed_length as usize];
        reader.read_exact(&mut buf)?;
        Ok(buf)
    }
}

pub struct ImgWbpTag {
    pub length: u32,
    pub data_pos: u64,
}

impl ImgWbpTag {
    fn parse<R: Read + Seek>(reader: &mut R, length: u32) -> Result<Self, Hg3TagError> {
        let data_pos = reader.stream_position()?;
        reader.seek_relative(length as i64)?;
        Ok(Self { length, data_pos })
    }

    // idk if webp is ALSO in bgr . so for now i am leaving it like this
    pub fn read<R: Read + Seek>(&self, reader: &mut R) -> Result<Vec<u8>, Hg3TagError> {
        reader.seek(SeekFrom::Start(self.data_pos))?;
        let mut buf = vec![0u8; self.length as usize];
        reader.read_exact(&mut buf)?;
        Ok(buf)
    }

    pub fn stream_read<R: Read + Seek>(
        &self,
        reader: &mut R,
        pos: u64,
        chunk_size: usize,
    ) -> Result<Vec<u8>, Hg3TagError> {
        let start_pos = self.data_pos + pos;
        let remaining_bytes = (self.length as u64).saturating_sub(pos);
        let read_size = chunk_size.min(remaining_bytes as usize);

        if read_size == 0 {
            return Ok(Vec::new());
        }

        reader.seek(SeekFrom::Start(start_pos))?;
        let mut buf = vec![0u8; read_size];
        reader.read_exact(&mut buf)?;
        Ok(buf)
    }
}

pub struct AtsTag {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub color: u32,
}

impl AtsTag {
    fn parse<R: Read>(reader: &mut R) -> Result<Self, Hg3TagError> {
        Ok(Self {
            x: reader.read_le::<i32>()?,
            y: reader.read_le::<i32>()?,
            width: reader.read_le::<u32>()?,
            height: reader.read_le::<u32>()?,
            color: reader.read_le::<u32>()?,
        })
    }
}

pub struct CpTypeTag {
    pub cp_type: u32,
}

impl CpTypeTag {
    fn parse<R: Read>(reader: &mut R) -> Result<Self, Hg3TagError> {
        Ok(Self {
            cp_type: reader.read_le::<u32>()?,
        })
    }
}

pub struct ImgModeTag {
    pub mode: bool,
}

impl ImgModeTag {
    fn parse<R: Read>(reader: &mut R) -> Result<Self, Hg3TagError> {
        Ok(Self {
            mode: reader.read_le::<u32>()? != 0,
        })
    }
}
