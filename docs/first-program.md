# Your first Scythe program

Use a build that lists `explain`, `fmt` and `lint` in `scythe --help`.
The original Windows preview at `6ce67f6` predates these commands.
Use [Windows setup](windows.md) or [Linux setup](../README.md#linux-x64).
On Windows, open PowerShell beside the compiler and replace `scythe`
in each command with `.\scythe.exe`.

## Move a player

Save this as `move.scy` in a writable folder.

```scythe
fn advance(position: float, speed: float, seconds: float) -> float {
    return position + speed * seconds
}

fn main() {
    let x = advance(2.0, 6.0, 0.5)
    print(x)
}

test "half a second" {
    assert advance(2.0, 6.0, 0.5) == 5.0
    assert advance(2.0, 6.0, 0.0) == 2.0
}
```

The player starts at 2 metres and travels 6 metres per second for half
a second. Multiplication happens first, so the player moves 3 metres.
`let` gets the type of `x` from the function result. `float` is a 64-bit
number. These small values have exact binary representations. For less
exact values, compare the absolute difference with a suitable tolerance.

```sh
scythe check move.scy
scythe run move.scy
scythe test move.scy --clean
```

You should see `5` and one passing test. Change only the speed in `main`
to `8.0` and run again. The result becomes `6`. The test still uses
`6.0` because it checks the function with its own inputs.

## Fix a real mistake

In the return expression, change `speed` to `speeed`. Keep the parameter
spelling unchanged. Run these commands in order.

```sh
scythe check move.scy
scythe explain E0302
scythe repair move.scy
```

The first command should fail on the misspelled name. The second explains
the error without opening a file. The third shows the change, compiles a
temporary copy and runs the test. Review the proposed name and make sure
the test exercised the edited expression. Only run repairs on trusted code.

```sh
scythe repair move.scy --apply
scythe test move.scy --clean
```

Reaper only writes after fresh passing tests cover every change. Passing
assertions cannot tell you whether you chose the right speed for your game.

## Format and check for unused code

Remove the spaces around the multiplication sign. Preview the result with
`scythe fmt move.scy`. Run `scythe fmt move.scy --write` to save, then
`scythe fmt move.scy --check` to confirm. The formatter adjusts spacing
and indentation, preserving line breaks, comments and literal spellings.

Try adding a function that nothing calls.

```scythe
fn bonus() -> int {
    return 10
}
```

Run `scythe lint move.scy`. Warning `W0001` means neither the program
nor a test can reach `bonus`. Try `scythe explain W0001`, then call
`print(bonus())` inside `main` and lint again. Lint never edits the file.

Finally, run `scythe build move.scy --release`. Start the optimized
program with `./build/move` on Linux or `.\build\move.exe` on Windows.
For a bigger experiment, open [jump.scy](../examples/jump.scy) and change
the lift. Predict the new height before running it.
