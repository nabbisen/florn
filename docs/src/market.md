# The market

The venue and its flow are a seeded model, not a real market: prices are in an invented currency, and nothing here predicts any real price.

Release 0.5.0 is the third domain, a market. Several agents, guests like any other, trade through sessions against one venue the Host runs; the venue keeps one order book for one instrument, matches by price and then by time, and tells each agent what happened to its orders. A seeded flow, Host code, stands for the crowd of small traders that gives a market its movement. A run of it repeats exactly: the same scenario and the same seed give the same trades, the same bars and the same digest under both Hosts. This chapter walks through the lab, says what the screens show, and says what the model is not. Writing an agent of your own is in [For module authors](./module-authors.md#writing-an-agent).

## The lab

`market-lab`, "A market: a price forms from orders", is the fourth learning lab, under the motor lab in the list. It is one venue, one flow, a market maker and two trend followers, for three minutes at a tick of one nanosecond: `tie = "by-seed"`, the instrument ACME in credits (CR), a price step of 0.01 CR. The two followers follow one rule, buy at market after two rising prices in a row and sell after two falling, four lots at a time, and differ in one thing, how late they are: `fast` is 1 ms from the venue and `slow` is 20 ms. At 60 s a shock moves the model price from 100.00 CR to 110.00 CR; at 120 s trading halts for ten seconds.

A scenario runs at the seed it declares (`[seed] root` in its file), never at one the application draws, so that a run repeats exactly, in this session and in every other, and the numbers below are what you will see. Another seed is another `[seed] root` in the file.

Choose it, and the lab opens as fast as possible (a nanosecond tick makes any slower pace take weeks). Press Run. The chart draws the price as candles, one per second, the ladder shows the five best levels of each side, and the table beside it gives each agent's position and what it has gained or lost. Three things are worth reading, each tested against the lab as shipped:

- **The price forms from the orders.** At 59 s the last price is 99.51 CR; the shock moves the flow's model price, and at 65 s the last price is 110.08 CR.
- **Latency is a difference in earnings.** At the end of the run, at the lab's seed, both followers are 228 lots short; `fast` has lost 629.53 CR and `slow` 667.73 CR, 38.20 CR more, only because everything it sees and sends is 19 ms later. At each of seeds 1 to 8 `fast` ends ahead of `slow`.
- **A halt refuses only what is on its way.** An agent that has seen the halt sends no order, so a halt refuses an order only if one was already travelling to the venue when the halt came: one order, or none. The lab's own halt at 120 s refuses none at this seed. The ladder says that trading is halted, and the chart shows a gap.

## Halting trading yourself

"Halt trading" and "Resume trading" are interventions of the market's own kinds, applied at the next instant boundary and recorded with the run, as every intervention is. Halt at a time at which an order is on its way, and the venue refuses it:

1. Write `151s` in the go-to field and press "Go to…". The run goes to 151 s at the pace it opened with and pauses.
2. Press "Halt trading". The ladder says that trading is halted.
3. Go to `161s`, press "Resume trading", and run to the end.

The timeline shows one order refused with `halted`, at 151.01 s: the slow follower's, which was 20 ms on its way when you halted. Halt at `150s` instead and nothing is on its way, so nothing is refused: the halt shows only in the ladder and as a gap in the chart. (The times of 131, 137, 144, 157, 161 and 171 s also find an order on its way at the lab's seed; 150 s does not.)

The timeline's default shows what happened to the market: changes, interventions, warnings, faults and refusals. Orders and the venue's reports, one record each, are a filter away. The maker's cancels that a fill overtook, refused `order-unknown`, are left out of the default: with latency a cancel can always arrive after the fill that used the order up, and the filter brings them back.

To keep what you did as part of the scenario, go back to `140s` (the application says what it will discard), press "Re-apply at its instant" for each of the two interventions and run to the end. Then press "Reset": a new run starts, and the interventions of the run that ended are listed under "Keep as scheduled changes of the scenario" to be kept. An intervention applied at once lands a step after the instant it was applied at, so keeping it would move it, and the application warns; one requested for its own instant is already where a change would put it, so these two carry no warning. Press that, save the scenario, and it halts and resumes at those times by itself: opened and run, it refuses the same order. Before the reset, export the run record with its trace; open the lab again and replay that record, in the application or with `florn replay`: the market compares exactly, and the answer is `matched`.

## What the screens show

**The chart** draws one candle per bar span in a single neutral ink: a thin line from the low to the high and a body from the open to the close, hollow when the close is above the open and filled when it is below, so that direction is never a colour alone. When more bars are in view than can each be 8 pixels wide, neighbouring bars are drawn as one: the first open, the highest high, the lowest low, the last close and the summed volume; a column that the window's edge cuts is narrower and holds only its own bars, and one too narrow for a body is drawn as a stroke. Volume is drawn below. The chart is one Tab stop; the arrow keys move its cursor by one bar (a run of spans that ended with no trade is one step, which the table reads as "no trade" from its first span's start to its last's end), Home and End go to the ends, the page keys by the window, and the table beside it lists the bar at the cursor: its time from and to, open, high, low, close, volume, trades, and its direction in words (rise, fall, unchanged). That table is what a screen reader reads.

While the run goes on, the chart follows it and holds its latest bars, as many as can be told apart at its width. **Fit** (`F`) shows the whole run, from its first instant, and keeps showing the whole of it as it goes on, and through Run and Reset; **Follow the run** (`Escape`) returns to the latest bars. A zoom or a drag holds the window where you put it until one of the two. When the run ends, a chart that follows it shows the whole run. After a go-back the chart is filled again from the run's record, up to the instant reached.

Four things the table can say instead of a bar, and what each means: **no trade** is a span that has ended with no trade in it, a gap in the chart and never a repeated price; **in progress, no trade yet** is the span that holds the run's instant before its first trade; **incomplete** is a span whose samples the display did not deliver, as when the run runs fast or the tab is behind another (the display is a live view, and the trace has everything), so the chart says so and fills itself from the trace when the run stops; **older than the chart holds** is a span before the oldest bar the chart keeps (4,096 samples a series), or before the checkpoint a resumed run came from, which the chart does not claim to know. At the end of a run the last span stays **in progress**, and says so. The chart itself writes "in progress" over that span. Of a span that has not begun, before a run or after the run's instant, nothing is said.

**The ladder** shows the best five levels of each side with their quantity, sells above and buys below, the spread between them, and the trading state when halted. **The profit and loss table** has a row for each agent with its position and its profit and loss, each with its sign and a word (`+12 lots (long)`, `-3 lots (short)`, `-12.50 CR (loss)`), and the flow's rows below, marked as the model's. An agent that has traded nothing has "no price yet", never zero. An agent that has faulted shows the word "faulted" and its time. The sessions' topology, the venue in the middle with each agent and flow around it, is the second view; selecting a session shows its latency and the delay of its market data.

Prices and amounts are written as a count of price steps times the price step, in the instrument's currency, `100.50 CR`, never as the count `10050`, by integer arithmetic and with the same digits in the chart, the ladder, the table and the inspectors.

## What the model is not

The venue and its flow are a seeded model. Its prices are in an invented currency, its flow is a random walk with orders around a model price, and its agents are examples; nothing here predicts any real price, and nothing here connects to any real market. There is one instrument and one venue. A market maker that does well in this lab has shown that a rule trades against this flow, and nothing more.

Two things about the venue's messages matter to anyone reading a trace or writing an agent. The venue **samples its market data once per tick**: when anything changes within a tick it sends one `market-data` at the start of the next, with the state at the end of the tick. So a halt that begins and ends within one tick is never seen in the data; it is told only by the rejections of the orders it refused. And the `throttled` notice, which tells an agent that messages of one instant were not sent, **has no fixed place among the venue's other messages** at its instant: an agent that needs to know what it sent reads its own session, not the order of the venue's answers around that notice.
