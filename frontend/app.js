import { LingkarSim } from "./simulator.js";
import { muxedDepositAddress } from "./muxed.js";

const NAMES = ["Sari (organizer)", "Budi", "Rina", "Agus", "Dewi"];
const CONTRIBUTION = 100; // demo base units per round
const ROUND_LEDGERS = 1000;

let sim;
let circleId;

function seed() {
  sim = new LingkarSim();
  circleId = sim.createCircle({
    organizer: NAMES[0],
    contribution: CONTRIBUTION,
    seats: NAMES.length,
    roundDurationLedgers: ROUND_LEDGERS,
  });
  for (const name of NAMES.slice(1)) sim.joinCircle(circleId, name);
  for (const name of NAMES) sim.fund(circleId, name, 10_000);
}

function depositAddress(muxedId) {
  const contract = document.getElementById("contractAddress").value.trim();
  try {
    return muxedDepositAddress(contract, muxedId);
  } catch {
    return "(invalid contract address)";
  }
}

function render() {
  const circle = sim.getCircle(circleId);
  const summary = document.getElementById("circleSummary");
  const recipient = circle.status === "Active" ? circle.members[circle.round].address : "—";
  summary.innerHTML = [
    `<span class="badge">circle #${circle.id}</span>`,
    `<span class="badge">${circle.status}</span>`,
    `<span class="badge">round ${Math.min(circle.round + 1, circle.seats)}/${circle.seats}</span>`,
    `<span class="badge">pot ${circle.pot}/${circle.contribution * circle.seats}</span>`,
    `<span class="badge">recipient: ${recipient}</span>`,
    `<span class="badge">ledger ${sim.ledger} · deadline ${circle.roundDeadlineLedger}</span>`,
  ].join(" ");

  const tbody = document.getElementById("members");
  tbody.innerHTML = "";
  for (const m of circle.members) {
    const tr = document.createElement("tr");
    const isRecipient = circle.status === "Active" && m.seat === circle.round;
    tr.innerHTML = `
      <td>${m.seat}${isRecipient ? " 👑" : ""}</td>
      <td>${m.address}${m.receivedPayout ? " ✓ received" : ""}</td>
      <td><code title="muxed id ${m.muxedId}">${depositAddress(m.muxedId)}</code></td>
      <td>${m.paidCurrentRound ? '<span class="paid">paid</span>' : "unpaid"}</td>
      <td>${m.missedRounds ? `<span class="missed">${m.missedRounds}</span>` : "0"}</td>
      <td>${m.balance}</td>`;
    const td = document.createElement("td");
    const btn = document.createElement("button");
    btn.textContent = `Contribute ${circle.contribution}`;
    btn.disabled = circle.status !== "Active" || m.paidCurrentRound;
    btn.onclick = () => act(() => sim.contribute(circleId, m.address, { viaMuxed: true }));
    td.appendChild(btn);
    tr.appendChild(td);
    tbody.appendChild(tr);
  }

  document.getElementById("claim").disabled = circle.status !== "Active";
  document.getElementById("log").textContent = sim.events
    .map((e) => JSON.stringify(e))
    .join("\n");
}

function act(fn) {
  try {
    fn();
  } catch (err) {
    alert(`Contract error: ${err.code ?? err.message}`);
  }
  render();
}

document.getElementById("advance").onclick = () =>
  act(() => {
    const circle = sim.getCircle(circleId);
    sim.advanceLedgers(Math.max(0, circle.roundDeadlineLedger - sim.ledger + 1));
  });

document.getElementById("claim").onclick = () =>
  act(() => {
    const circle = sim.getCircle(circleId);
    sim.claimPayout(circleId, circle.members[circle.round].address);
  });

document.getElementById("reset").onclick = () => {
  seed();
  render();
};

document.getElementById("contractAddress").addEventListener("input", render);

seed();
render();
