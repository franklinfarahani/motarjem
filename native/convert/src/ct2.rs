use anyhow::{Context, Result};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DType {
    F32,
    I8,
    I16,
    I32,
    F16,
    BF16,
}
impl DType {
    fn id(self) -> u8 {
        match self {
            Self::F32 => 0,
            Self::I8 => 1,
            Self::I16 => 2,
            Self::I32 => 3,
            Self::F16 => 4,
            Self::BF16 => 5,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tensor {
    pub name: String,
    pub shape: Vec<u32>,
    pub dtype: DType,
    pub bytes: Vec<u8>,
}

pub type ModelLayout = (String, u32, Vec<(String, Vec<u32>)>);

pub fn read_model(path: &std::path::Path) -> Result<ModelLayout> {
    let mut f = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let version = read_u32(&mut f)?;
    anyhow::ensure!(version == 6, "expected CT2 v6 model, found {version}");
    let name = read_string(&mut f)?;
    let revision = read_u32(&mut f)?;
    let count = read_u32(&mut f)?;
    let mut fields = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let name = read_string(&mut f)?;
        let mut rank = [0];
        f.read_exact(&mut rank)?;
        let mut shape = Vec::with_capacity(rank[0] as usize);
        for _ in 0..rank[0] {
            shape.push(read_u32(&mut f)?);
        }
        let mut kind = [0];
        f.read_exact(&mut kind)?;
        let size = read_u32(&mut f)?;
        f.seek(SeekFrom::Current(i64::from(size)))?;
        fields.push((name, shape));
    }
    let aliases = read_u32(&mut f)?;
    for _ in 0..aliases {
        let _ = read_string(&mut f)?;
        let _ = read_string(&mut f)?;
    }
    Ok((name, revision, fields))
}

pub fn write_model(
    path: &std::path::Path,
    spec_name: &str,
    revision: u32,
    tensors: &[Tensor],
    aliases: &[(String, String)],
) -> Result<()> {
    let mut f = File::create(path).with_context(|| format!("create {}", path.display()))?;
    write_u32(&mut f, 6)?;
    write_string(&mut f, spec_name)?;
    write_u32(&mut f, revision)?;
    write_u32(&mut f, tensors.len() as u32)?;
    for tensor in tensors {
        anyhow::ensure!(
            tensor.shape.len() <= u8::MAX as usize,
            "tensor rank too large: {}",
            tensor.name
        );
        write_string(&mut f, &tensor.name)?;
        f.write_all(&[tensor.shape.len() as u8])?;
        for dim in &tensor.shape {
            write_u32(&mut f, *dim)?;
        }
        f.write_all(&[tensor.dtype.id()])?;
        write_u32(&mut f, tensor.bytes.len() as u32)?;
        f.write_all(&tensor.bytes)?;
    }
    write_u32(&mut f, aliases.len() as u32)?;
    for (alias, target) in aliases {
        write_string(&mut f, alias)?;
        write_string(&mut f, target)?;
    }
    Ok(())
}

fn read_string(r: &mut impl Read) -> Result<String> {
    let mut b = [0; 2];
    r.read_exact(&mut b)?;
    let n = u16::from_le_bytes(b) as usize;
    anyhow::ensure!(n > 0, "empty CT2 string length");
    let mut value = vec![0; n];
    r.read_exact(&mut value)?;
    anyhow::ensure!(value[n - 1] == 0, "invalid CT2 string terminator");
    value.pop();
    Ok(String::from_utf8(value)?)
}
fn write_string(w: &mut impl std::io::Write, s: &str) -> Result<()> {
    let n = s.len() + 1;
    anyhow::ensure!(n <= u16::MAX as usize, "CT2 string too long");
    w.write_all(&(n as u16).to_le_bytes())?;
    w.write_all(s.as_bytes())?;
    w.write_all(&[0])?;
    Ok(())
}
fn read_u32(r: &mut impl Read) -> Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn write_u32(w: &mut impl std::io::Write, n: u32) -> Result<()> {
    w.write_all(&n.to_le_bytes())?;
    Ok(())
}
