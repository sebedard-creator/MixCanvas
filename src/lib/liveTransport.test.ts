import { describe, expect, it } from "vitest";

import { acceptTransportPoll, createLiveTransport } from "./liveTransport";
import type { TimelineTransportSnapshot } from "../timeline/types";

const STOPPED: TimelineTransportSnapshot = {
  status: "paused",
  positionBeat: 0,
  meterLeft: 0,
  meterRight: 0,
  meterOverload: false,
  meterReduction: false,
};

function at(positionBeat: number): TimelineTransportSnapshot {
  return { ...STOPPED, status: "playing", positionBeat };
}

describe("createLiveTransport", () => {
  it("ignores replies from before an edit, including after a quick restart", () => {
    const transport = createLiveTransport(at(4));
    const beforeEdit = transport.read();
    const paused = { ...STOPPED, positionBeat: 4 };
    const changes: TimelineTransportSnapshot[] = [];
    const publish = (state: TimelineTransportSnapshot) => {
      changes.push(state);
      transport.publish(state);
    };
    publish(paused);
    acceptTransportPoll(transport, beforeEdit, at(4.1), publish);
    expect(transport.read()).toBe(paused);
    const restarted = at(4);
    publish(restarted);
    acceptTransportPoll(transport, beforeEdit, STOPPED, publish);
    expect(transport.read()).toBe(restarted);
    acceptTransportPoll(transport, restarted, at(5), publish);
    expect(transport.read().positionBeat).toBe(5);
    acceptTransportPoll(transport, transport.read(), STOPPED, publish);
    expect(changes).toEqual([paused, restarted, STOPPED]);
  });

  it("gives the latest position to whoever asks, at any moment", () => {
    const transport = createLiveTransport(STOPPED);
    expect(transport.read().positionBeat).toBe(0);

    transport.publish(at(12.5));

    // Ce que lit une action déclenchée au clavier : la position d'maintenant,
    // pas celle du dernier rendu.
    expect(transport.read().positionBeat).toBe(12.5);
  });

  it("tells its subscribers, and stops once they leave", () => {
    const transport = createLiveTransport(STOPPED);
    const seen: number[] = [];
    const unsubscribe = transport.subscribe((snapshot) => seen.push(snapshot.positionBeat));

    transport.publish(at(1));
    transport.publish(at(2));
    unsubscribe();
    transport.publish(at(3));

    expect(seen).toEqual([1, 2]);
    // Parti ou non, l'abonné n'empêche pas la valeur d'avancer.
    expect(transport.read().positionBeat).toBe(3);
  });

  it("still serves the others when one leaves mid-delivery", () => {
    const transport = createLiveTransport(STOPPED);
    const seen: string[] = [];
    const unsubscribeFirst = transport.subscribe(() => {
      seen.push("first");
      unsubscribeFirst();
    });
    transport.subscribe(() => seen.push("second"));

    transport.publish(at(1));

    // Un panneau démonté pendant que le transport avance ne doit pas priver le
    // VU-mètre de sa mesure.
    expect(seen).toEqual(["first", "second"]);
  });
});
