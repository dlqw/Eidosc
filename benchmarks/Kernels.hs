{-# LANGUAGE BangPatterns, ForeignFunctionInterface #-}
module Kernels where

import Control.Exception (bracket)
import Data.Int (Int32)
import Data.Word (Word32)
import Foreign.Marshal.Alloc (free)
import Foreign.Marshal.Array (mallocArray)
import Foreign.Storable (peekElemOff, pokeElemOff)

foreign export ccall "ed_repeatTwice" repeatTwice :: Int32 -> Word32 -> Word32
foreign export ccall "ed_readings" readings :: Int32 -> Word32 -> IO Word32

repeatTwice :: Int32 -> Word32 -> Word32
repeatTwice 0 !seed = seed
repeatTwice n !seed = repeatTwice (n-1) (twice (+1) seed * 1664525 + 1013904223)
  where twice f x = f (f x)

readings :: Int32 -> Word32 -> IO Word32
readings size seed = bracket (mallocArray n) free $ \xs -> do
    let fill !i | i == n = pure ()
                | otherwise = pokeElemOff xs i (fromIntegral i) >> fill (i+1)
        adjust !i | i == n = pure ()
                  | otherwise = do
                        x <- peekElemOff xs i
                        pokeElemOff xs i (x+seed)
                        adjust (i+1)
        total !i !acc | i == n = pure acc
                      | otherwise = do
                            x <- peekElemOff xs i
                            total (i+1) (acc+x)
    fill 0
    adjust 0
    total 0 0
  where n = fromIntegral size


foreign export ccall "ed_repeatLocal" repeatLocal :: Int32 -> Word32 -> Word32

repeatLocal :: Int32 -> Word32 -> Word32
repeatLocal 0 !seed = seed
repeatLocal n !seed = repeatLocal (n-1) (update seed + update 3)
  where step a b = a * b + fromIntegral n
        update = step seed


foreign export ccall "ed_readingsDirect" readingsDirect :: Int32 -> Word32 -> Word32
foreign export ccall "ed_rangeChecksum" rangeChecksum :: Int32 -> Word32 -> Word32

readingsDirect :: Int32 -> Word32 -> Word32
readingsDirect n seed = loop 0 0
  where loop !i !acc
          | i == n = acc
          | otherwise = loop (i + 1) (acc + (fromIntegral i + seed))

rangeChecksum :: Int32 -> Word32 -> Word32
rangeChecksum n = loop 0
  where loop !i !acc
          | i == n = acc
          | otherwise = loop (i + 1) (acc * 31 + fromIntegral i)
