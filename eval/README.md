# How well utterances are sorted

`score.py` compares what the app makes of utterances with what a person expects. The rules (pairing, types, dates, pass
lines) and the 80 made-up utterances were written before the first run, by someone who did not write the instructions
for the model. The instructions in `crates/daybook-core/src/sort.txt` were improved with the odd-numbered utterances only.

    cargo run -p daybook-core --example sort_file eval/utterances.jsonl OUT.jsonl
    eval/score.py eval/utterances.jsonl OUT.jsonl --show odd

`questions.jsonl` is scored in the same way. It has questions about the daybook itself ("what did I say about the dentist"), also as
an interruption, and is there because the first set has hardly any, and the app once missed half of them. Its even lines were written
before the fix and not used for it.

`utterances.jsonl` holds them with what is expected. `score.py` prints the totals of the even-numbered ones, which were not looked
at, and with `--show odd` the differences in the odd-numbered ones. The model answers a little differently each time, so run it three times.
