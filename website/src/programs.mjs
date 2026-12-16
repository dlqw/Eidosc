import { createHash } from 'node:crypto'

export const programs = [
  {
    file: 'triples',
    comment: ['编译器会在编译时算出全部结果。', 'The compiler finds all three triples at compile time.'],
    title: ['编译期计算', 'Compile time'],
    expanded: 'main',
    note: [
      '这段程序会找出三条边都小于 14 的整数直角三角形。<code>@collect</code> 会枚举边长并筛选结果。因为 <code>@eval</code> 要求编译器提前算完 <code>triangles(14)</code>，所以运行时的 <code>main</code> 会直接返回三个三元组。',
      '<code>@collect</code> finds integer right triangles with all sides below 14. With <code>@eval</code>, the compiler evaluates the search and puts the three triples directly in <code>main</code>.',
    ],
  },
  {
    file: 'derive',
    title: ['派生 map', 'Deriving map'],
    expanded: 'Functor(Track).map',
    note: [
      '<code>Track</code> 里保存了一个按时间计算坐标的函数。编译器会根据函数返回值的类型派生 <code>map</code>。调用 <code>x.map</code> 时，程序会组合两个函数。直到 <code>sample</code> 传入时间，程序才会算出坐标。',
      '<code>Track</code> stores a function from time to a coordinate. Eidos derives <code>map</code> by composing a transformation with that function. No coordinates are computed until <code>sample</code> supplies a time.',
    ],
  },
  {
    file: 'mirror',
    title: ['语法宏', 'Syntax macros'],
    expanded: 'main',
    note: [
      '<code>@mirror</code> 会生成一个角度和它的镜像角。遇到字面量时，宏会直接插入这个值。遇到表达式时，宏只会计算它一次。编译器会给宏里的 <code>angle</code> 分配独立的名字，所以外层的 <code>angle</code> 仍然是 30。',
      '<code>@mirror</code> returns an angle and its reflection. The macro can splice a literal twice. For an expression it introduces a temporary so the input is evaluated once. The compiler keeps the two bindings named <code>angle</code> distinct.',
    ],
  },
  {
    file: 'repeat',
    title: ['多态字段', 'Polymorphic fields'],
    note: [
      '<code>forall a</code> 写在 <code>Repeat</code> 的字段上。每次调用这个字段时，编译器都会单独推断 <code>a</code>。同一个 <code>twice</code> 会先处理整数，再处理整个数组。',
      '<code>forall a</code> belongs to the field inside <code>Repeat</code>. Each use of that field chooses a fresh type. The same <code>twice</code> operates on an integer and then on an entire array.',
    ],
  },
  {
    file: 'brighten',
    title: ['向量运算', 'SIMD'],
    note: [
      '程序会给四个颜色通道分别加上 24，超过上限的值会停在 255。<code>@noalloc</code> 要求 <code>brighten</code> 不分配堆内存。生成原生程序时，<code>@requireSimd</code> 还会让编译器检查机器指令。如果你用 <code>--scalar</code> 关闭向量化，编译器就会报错 <code>E602</code>。',
      'Saturating addition raises each channel by 24 and clamps it at 255. <code>@noalloc</code> forbids heap allocation in <code>brighten</code>. On native builds, <code>@requireSimd</code> checks the generated machine instructions. Requesting <code>--scalar</code> produces error <code>E602</code>.',
    ],
  },
]

export function sourcePath(name) {
  return (name === 'calibrate' ? 'examples/' : 'website/examples/') + name + '.eidos'
}

export function digest(source) {
  return createHash('sha256').update(source.replaceAll('\r\n', '\n')).digest('hex')
}
