# The learning lab

The lab is the bundled scenario `ospf-lab`: four routers running the OSPF subset of RFC 008 rule 21, in a ring with a chord, with a link that breaks and heals while the run goes on. It is the first entry under "Learning labs" in the application, and it is the scenario the journeys of the acceptance criteria drive in every browser. This chapter is a walk through it, then a word on the other bundled scenarios.

## Before you start

Open the application (the [interface chapter](./interface.md) says how to serve or build it) and choose "OSPF: a ring with a chord" under "Learning labs". The topology shows r1 to r4 in a ring, r1-r2, r2-r3, r3-r4 and r4-r1, and a fifth connection, the chord r1-r3, whose ports carry a cost of 5 where every other port costs 1. The actors list beside the canvas is its twin: each router there is a Tab stop, and Enter selects it as a click on the canvas does.

Nothing has run yet. The lab opens at 1,000 ticks per second. Set the speed to a slower value first, 100 ticks per second, so that frames are drawn in flight; the lab's own pace, 1,000 ticks per second and more, comes later.

## What you will see

**Hellos and adjacencies, ticks 0 to 200.** Every router says hello on each of its interfaces every 50 ticks: the packet carries its router id, its intervals and the ids it has heard on that interface. A router that hears its own id in a neighbour's hello declares the adjacency full. Select r1 and watch the inspector: its latest telemetry lists a `neighbour` report per port, and each goes from down to full within two hello periods. The timeline shows the activations as they happen; filter by actor to follow one router.

**Flooding, ticks 100 to 400.** A router whose adjacency went full sends its whole link-state database to the new neighbour and originates its own router-LSA, a list of its neighbours with their costs, with a sequence number. Each router floods what it receives to its other full adjacencies and acknowledges it. In the timeline, the sends with an `update` packet are the flood; open one with its row and the message inspector decodes it: the type, the sender, the area, then each LSA as `origin#sequence[neighbour:cost, ...]`.

**Convergence, from tick 400.** With every LSA in every database, each router runs Dijkstra over the graph and reports a `route` per destination: the next hop's port and the cost. In r1's inspector, r3 is reached the short way round, through r2 or r4 at cost 2, not over the chord that costs 5. The inspector shows the routes as they are reported; a route that changes is reported again with its new next hop, and a route that disappears is withdrawn.

**The break, tick 1,500.** The scenario schedules the link r2-r3 to be disabled at 1,500. The connection is drawn dashed; frames that were in flight on it still arrive, and sends after the instant are dropped. The routers notice through the dead interval: 200 ticks without a hello and the adjacency goes down. Both r2 and r3 then withdraw the adjacency, re-originate their LSAs with a higher sequence number, and the flood carries the change round the ring. Routes to the far side move: r2 now reaches r3 round the other way, through r1 and r4, at cost 3; the chord would cost 6. Watch the `route` reports in r2's inspector change within two hello periods of the dead interval's end.

**The repair, tick 3,000.** The link is enabled again. Hellos cross it, the adjacency goes full once more, the LSAs are re-originated and the routes return to their first values. The run ends at 4,500.

## What to try

- **Break a different link.** Select the connection r3-r4 on the canvas, or from the timeline, and use "Take this link down at the next instant" in its inspector. The intervention is listed under "Interventions" with the instant at which it applied, and r4 now reaches the others over r1. Bring it back up the same way.
- **Take a router down.** Select r2 and take it down. Its neighbours' dead intervals expire, they re-originate, and r2's own LSA ages out of every other router's routes; the destination disappears from the inspectors.
- **Step through the break.** Pause before 1,500, set the step unit to one event, and step: each activation is one line in the timeline and one change on the canvas.
- **Replay.** Export the run record after the run ends (the preview says what the file contains: the inputs, the interventions and the trace, never a payload unless you kept them). Then replay it: the application executes the scenario again from the inputs, applies your interventions at their instants, and reports whether the digest matched. It will.
- **Save and reload.** Save the scenario, open it again, and the schedule, the attributes and the costs are as you left them; the ended run's interventions can be kept as scheduled changes.

The same scenario runs on the command line, with the seed the kit records in `scenarios/digests.toml`:

```sh
florn run scenarios/ospf-lab.toml --modules scenarios/modules --seed 1
```

The `chain` line is the run's digest, and it is the same digest the application shows, on every supported engine.

## What the subset leaves out

The guest implements one area, point-to-point adjacencies, router-LSAs with sequence numbers and acknowledgements, and Dijkstra. Anything else is refused rather than approximated, and the refusal is a line in the diagnostic log and under "States": a router whose `area` is not 0 stays idle and says why; a second router on the same interface is refused once per port; hellos with other intervals or from another area are ignored with a reason. The bundled scenario `ospf-outside` shows the first of these: r2 is in area 1, logs its refusal, and r1 keeps saying hello to nobody.

## The second lab: BGP

`bgp-lab` is the second learning lab, "BGP: a path chosen by policy", under the OSPF lab in the list. Four routers in four autonomous systems: r1 has sessions to r2 and r3, both have sessions to r4, which originates one prefix. A session comes up over its link in three steps and is kept alive by keepalives under a hold time; the peer reports in the inspector and the timeline show the states. r1 holds two paths with one autonomous system between on each and chooses by local preference, a parameter of its port to r2, not by length. At tick 1,000 the link r1-r2 goes down and both ends drop the session at once: r1 withdraws what it learned there and chooses the path through AS 3. At 2,000 the link returns and local preference brings the first path back. The story under the lab says what to try: take r2 down and watch r1's hold timer expire 90 ticks after the last frame; make the local preferences equal and watch the tie go to the MED r4 set towards each neighbour, then to the lower router id. The subset, its refusals and its frames are RFC 011; `bgp-outside` puts two routers of one autonomous system on a link, which both refuse with the reason logged.

## The third lab: the motor

`motor-lab` is the third learning lab, "Motor control: a PID loop holds a speed", the circuit's. A DC motor on a 12 V source, a sensor that reads its speed every millisecond (`m1.speed`) and a PID controller (`pid`) that sets the source's command from that speed and a set point of 100 rad/s. The application opens it on the **schematic**, which draws every actor as a box with its pins on the top edge and its signal ports on the bottom, every net as a bus with the ground marked, and every signal as an arrow from its producer to its consumers; the **plots** panel under it draws the speed over logical time, and the table beside the plots is its accessible twin.

Press Run: the lab opens as fast as possible (its tick is a nanosecond, so a slow pace would take weeks), and the plots show the whole run when it ends; "Fit" above them brings the whole run back after you have moved or zoomed it. The speed rises from rest, overshoots to about 122 rad/s at 0.18 s, rings down and is within a rad/s of the set point by about 0.8 s. Turn on the controller's series (`pid.output`, `pid.input`, `pid.error`) with the toggles beside the plots: its output is at its limit of 1 for the first 0.1 s and each sample is a step held to the next, which is what the plant sees. At one second a load torque of 0.02 N·m is applied, a scheduled change of the constant `tl`: the speed dips by about 1 rad/s and the controller drives harder until it is back. The keyboard reads the plots: click or Tab to the plots, then the left and right arrows move the cursor by one sample of the focused series, up and down choose the series, Home and End go to its ends, Page up and Page down move by the window, and Escape follows the run again; the table gives each shown series' value at the cursor.

Select the motor in the actors list to read its pin voltages, current and speed from the last accepted step, and the world to read the solver's step, the iterations of the last advance and the rejections so far. **Change the set point:** select the constant `sp`, type `150rad/s` in the field the inspector offers and press "Set": an intervention of kind `source`, applied at the next instant boundary and recorded as an input of the run, so that the exported record replays it. Export the run record with "Include payload bytes in the record" ticked (the preview says the payload bytes are included) and replay it, here or with `florn replay`: the replay reads `matched` (or `within-tolerance`, RFC 013 rule 20); without the payload bytes the chains alone are compared, and agree. To see the solver limit a run, open a copy of the scenario with `step = "1ns"` and `control = "fixed"` in its `[circuit]` table: the status line says "Limited by: the solver" with the step beside it.

## The fourth lab: the market

`market-lab` is the fourth learning lab, "A market: a price forms from orders", the market's. The venue and its flow are a seeded model, not a real market: prices are in an invented currency, and nothing here predicts any real price. One venue, one flow, a market maker and two trend followers that follow one rule and differ only in their latency, 1 ms and 20 ms, for three minutes; a shock at 60 s and a halt at 120 s. Press Run, read the price forming in the chart, and compare the two followers' rows in the table. The [market chapter](./market.md) walks through it, shows how to halt trading yourself at a time at which an order is on its way, and says what the model is not; "Writing an agent" in [For module authors](./module-authors.md#writing-an-agent) is how to add an agent of your own.

## The other bundled scenarios

| Scenario | What to watch |
|---|---|
| `dv-triangle` | Three distance-vector routers advertising every 100 ticks with split horizon; the link r1-r2 breaks at 1,000 and heals at 2,000; the routes reconverge through r3 and back within three periods. |
| `dv-chain` | Four distance-vector routers in a line with `infinity = 3`: the far ends never install each other, and a route beyond the horizon is never advertised. |
| `net-delay` | A 1,500-byte frame over a 20 ns link at 1000 Gbit/s arrives 32 ticks after it was sent, and the echo 32 later: delay plus serialisation. |
| `net-loss` | Ten thousand frames at `loss = 0.1`, drawn from the link's own stream: between 900 and 1,100 are lost, the same ones on every engine. |
| `net-jitter` | Every arrival within `[delay, delay + jitter]`. |
| `net-link-down` | The link goes down at 300 and up at 600; `on-link` at both ends; frames in flight arrive; sends while down are dropped. |
| `net-lan` | A lan of three: a frame reaches the two others, each with its own loss draw. |
| `net-blackhole` | The `network/blackhole` built-in drops every frame and reports the count, unmetered. |

Each has a story under "Learning labs" in both languages, and each has a recorded digest in `scenarios/digests.toml` that the conformance kit checks natively and in Chromium, Firefox and WebKit.
