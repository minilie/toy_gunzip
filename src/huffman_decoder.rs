fn reverse_bits(mut bits: u32) -> u32 {
    bits = (bits & 0xFF00) >> 8 | (bits & 0x00FF) << 8;
    bits = (bits & 0xF0F0) >> 4 | (bits & 0x0F0F) << 4;
    bits = (bits & 0xCCCC) >> 2 | (bits & 0x3333) << 2;
    bits = (bits & 0xAAAA) >> 1 | (bits & 0x5555) << 1;
    bits
}

use crate::error::{Error, Result};
use crate::codebook::CodeBook;

const NUM_BITS_FIRST_LOOKUP: u32 = 9;

pub struct HuffmanDecoder {
    lookup: Vec<(u32, u32)>,
    primary_mask: u32,
    secondary_mask: u32,
}

impl HuffmanDecoder {
    pub fn new(codebook: CodeBook) -> Self {
        let mut lookup = Vec::new();
        let max_nbits = codebook.max_length();
        let (nbits, secondary_mask) = if max_nbits > NUM_BITS_FIRST_LOOKUP {
            (
                NUM_BITS_FIRST_LOOKUP,
                (1 << (max_nbits - NUM_BITS_FIRST_LOOKUP)) - 1,
            )
        } else {
            (max_nbits, 0)
        };

        let primary_mask = (1 << nbits) - 1;

        lookup.resize(1 << nbits, (0, 0));
        for (symbol, (mut bitcode, len)) in codebook.into_iter().enumerate() {
            if len == 0 {
                continue ;
            }

            bitcode = reverse_bits(bitcode);
            bitcode >>= 16 - len;
            if len <= nbits {
                let delta = nbits - len;
                for idx in 0..(1 << delta) {
                    // 假设符号"B"的规范哈夫曼码是1000111，实际上我们在压缩文件内的字节流对应的内容也是1000111xx。
                    // 只是我们的BitReader读入的时候按照小端存储，变成了xx0 1 1 1 0 0 0 1，所以我们需要反转规范码，然后再或上(idx << len)以适配xx
                    // 实际上xx可能是后面的符号的规范码的一部分，所以无论后面长什么样，也就是所有的(idx << len)这部分内容都不影响我们识别符号"B"
                    lookup[(bitcode | (idx << len)) as usize] = (symbol as u32, len);
                }
            } else {
                let base = (bitcode & primary_mask) as usize;
                let offset = if lookup[base].0 == 0 {
                    // 因为哈夫曼编码的特殊性，没有哪一个符号的码会是另一个符号的码的前缀
                    // 这决定了我们在第一级表中存储的那个指向第二级表的标签，永远不会被一个正好9位码长的符号访问到
                    let offset = lookup.len() as u32;
                    lookup[base] = (offset, len);
                    let new_len = lookup.len() + (1 << (max_nbits - nbits));
                    lookup.resize(new_len, (0, 0));
                    offset
                } else {
                    lookup[base].0
                };
                let secondary_len = len - nbits;
                let base = offset + ((bitcode >> nbits) & secondary_mask);
                for idx in 0..(1 << (max_nbits - len)) {
                    lookup[(base + (idx << secondary_len)) as usize] = (symbol as u32, len);
                }
            }
        }
        
        Self {
            lookup,
            primary_mask,
            secondary_mask,
        }
    }

    pub fn decode(&self, bits: u32) -> Result<(u32, u32)> {
        let (symbol, len) = self.lookup[(bits & self.primary_mask) as usize];
        if len == 0 {
            Err(Error::HuffmanDecoderCodeNotFound)
        } else if len <= NUM_BITS_FIRST_LOOKUP {
            Ok((symbol, len))
        } else {
            let base = symbol as usize;
            let idx = (bits >> NUM_BITS_FIRST_LOOKUP) & self.secondary_mask;
            Ok(self.lookup[base + idx as usize])
        }
    }
}