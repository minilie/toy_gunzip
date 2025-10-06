use std::io::Read;
use std::mem::size_of;

pub trait BitRead: Read { // 想要实现BitRead trait的必须先实现Read trait
    /// peak at least 24-bits without consuming
    /// returns error if less than 24-bits are remaining
    /// the caller is expected to apply the mask
    fn peek_bits(&mut self) -> std::io::Result<u32>;

    /// consume n-bits
    fn consume(&mut self, n: u32);

    /// consume 0 to 7 bits to byte-align
    fn byte_align(&mut self);

    /// read up to 24-bits and consume
    /// return error if less than n-bits are remaining
    #[inline(always)]
    fn read_bits(&mut self, n: u32) -> std::io::Result<u32> {
        debug_assert!(n <= 24);
        let bits = self.peek_bits()?; // ?表示如果有结果就解包(unwrap)出来，如果是Err就报错
        self.consume(n);
        Ok(bits & ((1 << n) - 1)) // TODO
    }

    /// indicate whether there is more data, even a single bit left
    /// it may refill the buffer
    fn has_data_left(&mut self) -> std::io::Result<bool>;

}

const BUFFER_SIZE: usize = 16 << 10;

pub struct BitReader<R: Read> {
    read: R,
    nbits: u32,
    buf: Vec<u8>,
    begin: usize,
    cap: usize,
}

impl<R: Read> BitReader<R> {
    pub fn new(read: R) -> Self {
        Self {
            read,
            nbits: 0,
            buf: vec![0; BUFFER_SIZE],
            begin: 0,
            cap: 0,
        }
    }

    fn buffer(&self) -> &[u8] {
        &self.buf[self.begin..self.cap]
    }

    /// # bits remaining within the buffer
    fn bit_len(&self) -> usize {
        self.buffer().len() * 8 - self.nbits as usize
    }

    /// refill buffer
    /// returns # additional bytes added to buffer
    fn fill_buf(&mut self) -> std::io::Result<usize> {
        self.buf.copy_within(self.begin..self.cap, 0); // 将begin到cap的内容拷贝到索引0开始的位置
        self.cap -= self.begin; // 正确移动cap指针
        self.begin = 0; // 正确置位begin
        let n = self.read.read(&mut self.buf[self.cap..])?; // 调用结构体内的read的read方法，由Read trait提供，将内容读入cap到数组结尾的可用空间
        self.cap += n; // cap正确指向读取后的末尾
        Ok(n)
    }

}

impl<R: Read> Read for BitReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.byte_align(); // 先对齐字节，把之前bit read的不足一个字节的内容丢弃
        let mut n = buf.len().min(self.buffer().len()); // 选外部buf可容纳的长度以及内部缓冲区的可用长度的最小值作为n
        buf[..n].copy_from_slice(&self.buffer()[..n]); // 将内部缓冲区的n个长度拷贝出去
        self.begin += n; // 标记长度n已被拷贝出去

        n += self.read.read(&mut buf[n..])?; // 直接调用read将数据从文件读到外面的数组
        Ok(n)
    }
}

impl<R: Read> BitRead for BitReader<R> {
    fn byte_align(&mut self) {
        if self.nbits > 0 { // 如果有读到一半的字节，直接丢弃
            self.nbits = 0;
            self.begin += 1;
        }
    }

    #[inline(always)]
    fn consume(&mut self, n: u32) {
        debug_assert!(self.bit_len() >= n as usize); // n其实代表的是几位bit
        self.nbits += n; // 消费了多少bits
        self.begin += (self.nbits / 8) as usize; // 移动begin，因为消费的可能是多个字节
        self.nbits %= 8; // 既然移动了begin，那就需要更新nbits
    }

    #[inline(always)]
    fn peek_bits(&mut self) -> std::io::Result<u32> {
        while self.buffer().len() < size_of::<u32>() { // peek需要4个字节
            if self.fill_buf()? == 0 { // 进行读入
                return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
            }
        }
        let bits = u32::from_le_bytes( // 转换前4个字节为小端序
            self.buf[self.begin..self.begin + size_of::<u32>()]
                .try_into()
                .unwrap(),
        );
        Ok(bits >> self.nbits) // 移位保证已经被消费的nbits不影响整体内容
    }

    fn has_data_left(&mut self) -> std::io::Result<bool> {
        Ok(!self.buffer().is_empty() || self.fill_buf()? != 0)
    }
}

pub trait ReadUntil {
    fn read_until(&mut self, byte: u8, buf: &mut Vec<u8>) -> std::io::Result<usize>;
}

impl<R: Read> ReadUntil for BitReader<R> {
    fn read_until(&mut self, byte: u8, buf: &mut Vec<u8>) -> std::io::Result<usize> {
        self.byte_align();
        let mut n = 0;
        loop {
            match self.buffer().iter().position(|x| *x == byte) {
                Some(pos) => {
                    buf.extend_from_slice(&self.buffer()[..pos + 1]); // 将缓冲区的内容追加到传入的数组切片：buf内
                    n += pos + 1;
                    self.begin += pos + 1;
                    return Ok(n);
                }
                None => {
                    buf.extend_from_slice(self.buffer());
                    n += self.buffer().len();
                    self.begin = self.cap;
                    if self.fill_buf()? == 0 { // 填充字节数为0时返回，也就是说不断读取文件内容填充缓冲区，然后找到\0字符
                        return Ok(n);
                    }
                }
            }
        }
    }
}

impl<R: ReadUntil> ReadUntil for &mut R { // 对于已经实现ReadUntil的R，为它的可变引用：& mut R实现ReadUntil
    fn read_until(&mut self, byte: u8, buf: &mut Vec<u8>) -> std::io::Result<usize> {
        (**self).read_until(byte, buf) // 这里因为是为&mut R实现，所以传入参数前self是&mut R，在函数体内的self为&mut &mut R，所以*R = &mut R，**R = R
    }
}

impl<R: BitRead> BitRead for &mut R {
    #[inline(always)]
    fn peek_bits(&mut self) -> std::io::Result<u32> {
        (**self).peek_bits()
    }

    #[inline(always)]
    fn consume(&mut self, n: u32) {
        (**self).consume(n)
    }

    fn byte_align(&mut self) {
        (**self).byte_align()
    }

    fn has_data_left(&mut self) -> std::io::Result<bool> {
        (**self).has_data_left()
    }
}