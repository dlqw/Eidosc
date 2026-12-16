module timed
import std/num/int32
import std/os/env
import std/os/file
import std/os/path
import std/num/int64
extern import
  c file "ticks.c"
extern ticks() : console int64
  c inline "sampleticks()"
fun build(n : int32, xs : list<int32>) : div list<int32>
  if n == 0.int32 then xs else build(n - 1.int32,Cons(n,xs))
fun checksum(xs : list<int32>) : int32
  xs.foldl(0.int32, fn(a,x) a * 31.int32 + x)
fun work(mode : string,n : int) : div int32
  if mode == "array" then
    val v = vector-init-total(n,fn(i) i.int32)
    val w = v.map(fn(x) x + 1.int32)
    var a := 0.int32
    w.foreach fn(x)
      a := a * 31.int32 + x
    a
  elif mode == "shared" then
    val xs = build(n.int32,Nil)
    val r = checksum(xs.map(fn(x) x + 1.int32))
    r + checksum(xs)
  else
    checksum(build(n.int32,Nil).map(fn(x) x + 1.int32))
pub fun main()
  match get-args()
    Cons("text",Cons(name,_)) ->
      val start = ticks()
      val res = read-text-file(path(name)).replace-all(",", "::").count
      val stop = ticks()
      println(res.show)
      println((stop - start).show)
    Cons(mode,Cons(num,_)) ->
      val n = num.parse-int.default(0)
      val start = ticks()
      val res = work(mode,n)
      val stop = ticks()
      println(res.show)
      println((stop - start).show)
    _ -> println("args")
