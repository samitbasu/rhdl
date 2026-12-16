# Run

Recall from [here](../../circuits/simulation.md) that the `Circuit` trait included a `sim` method:

```rust
{{#rustdoc_include ../../code/src/simulations.rs:run-circuit}}
```

and that a simulation loop would need to look something like this to drive the simulation:

```rust
{{#rustdoc_include ../../code/src/simulations.rs:test_sim}}
```

To facilitate tracing, we will also want to establish the time `t0` associtated with each input sample.  We do this with the [TimedSample](../time.md) struct, which associates a time with each input sample.  

RHDL provides an extension trait that gives us the `run` method on our `Circuit`:
Essentially, assuming:

- You have some thing `i` which implements `IntoIterator`, with an `Item = TimedSample<I>` where `I` is the circuit input type.
- You have a circuit `x` with input type `I` and output type `O`.
- Calling `x.run(i)` will return a `Result`, holding a new iterator that yields items of type `TracedSample<I,O>`.

Before it simulates anything, `run` compiles the circuit and checks it for logic loops.  If the circuit does not compile, or contains a loop, you get the error instead of a simulation.  That is why the examples call `x.run(i)?`.

In practical terms, this means that if you can generate a sequence of timed input samples of type `I`, then the `x.run()` method will transform these into a sequence of traced samples of type `TracedSample<I,O>`, which is quite handy for testing.  To use this, you need to `use` the extension trait, `RunCircuitExt`, which is included in the prelude.

Here is the previous example, rewritten to use the extention trait:

```rust
{{#rustdoc_include ../../code/src/simulations.rs:test_sim_ext}}
```

Similarly for `impl Synchronous`, the `RunSynchronousExt` trait provides a `run` method that works similarly, but also preserves the clock and reset information. 

```rust
{{#rustdoc_include ../../code/src/simulations.rs:run_synchronous_ext}}
```

The blanket implementation is as follows:

```rust
{{#rustdoc_include ../../code/src/simulations.rs:run_synchronous_ext_impl}}
```

and provides a `.run` method for any `impl Synchronous`.

 Essentially, assuming:

- You have some thing `i` which implements `IntoIterator`, with an `Item = TimedSample<(ClockReset, I)>` where `I` is the circuit input type.  Clock and reset information are contained in the `ClockReset` part of the tuple.
- You have a synchronous circuit `x` with input type `I` and output type `O`.
- Calling `x.run(i)` will return a `Result`, holding a new iterator that yields items of type `TracedSample<(ClockReset,I),O>`.

If your test fixture contains parts that exist only for simulation, they cannot be compiled to hardware, and `run` will return an error.  In that case, use `x.run_unchecked(i)`, which skips the checks and returns the iterator directly.

In practical terms, this means that if you can generate a sequence of timed input samples of type `(ClockReset, I)`, then the `x.run()` method will transform these into a sequence of traced samples of type `TracedSample<(ClockReset, I),O>`.

For completeness, here is an example of using the `RunSynchronousExt` trait:

```rust
{{#rustdoc_include ../../code/src/simulations.rs:counter-iter-ext}}
```

If the `post_process` function were to write out the output samples, you would get the following table of outputs:

{{#include ../../code/counter.txt}}

As we will see later, you can also collect the output of the `run` method into a container to generate a complete trace of the simulation.

```rust
{{#rustdoc_include ../../code/src/simulations.rs:counter-iter-svg}}
```

with a resuling SVG trace that looks like this:

![Counter Trace](../../code/counter_iter.svg)