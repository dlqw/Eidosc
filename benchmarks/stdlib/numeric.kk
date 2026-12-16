module numeric
import std/num/int32
import std/num/int64
import std/os/env
extern import
  c file "ticks.c"
extern ticks() : console int64
  c inline "sampleticks()"

fun step32(n : int32, x : int32) : div int32
  if n == 0.int32 then x else step32(n - 1.int32, x * 31.int32 + 1.int32)

fun step64(n : int32, x : int64) : div int64
  if n == 0.int32 then x else step64(n - 1.int32, x * 31.int64 + 1.int64)

fun step(n : int32, x : int, modulus : int) : div int
  if n == 0.int32 then x else step(n - 1.int32, (x * 31 + 1) % modulus, modulus)

// FIFO batch built with Koka lists. All insertions precede all removals.
fun enqueue(n : int32, back : list<int32>) : div list<int32>
  if n == 0.int32 then back else enqueue(n - 1.int32, Cons(n,back))

fun work(mode : string, n : int32) : div string
  if mode == "i32" then step32(n, 7.int32).show
  elif mode == "i64" then step64(n, 7.int64).show
  elif mode == "queue" then enqueue(n,Nil).reverse.foldl(0.int32,fn(s,x) s * 31.int32 + x).show
  elif mode == "u24" then step(n,7,16777216).show
  elif mode == "u65" then step(n,7,36893488147419103232).show
  elif mode == "u128" then step(n,7,340282366920938463463374607431768211456).show
  elif mode == "u257" then step(n,7,231584178474632390847141970017375815706539969331281128078915168015826259279872).show
  elif mode == "u1024" then step(n,7,179769313486231590772930519078902473361797697894230657273430081157732675805500963132708477322407536021120113879871393357658789768814416622492847430639474124377767893424865485276302219601246094119453082952085005768838150682342462881473913110540827237163350510684586298239947245938479716304835356329624224137216).show
  else "invalid mode"

pub fun main()
  match get-args()
    Cons(mode,Cons(num,_)) ->
      val n = num.parse-int.default(0).int32
      val start = ticks()
      val res = work(mode,n)
      val stop = ticks()
      println(res)
      println((stop - start).show)
    _ -> println("args")
