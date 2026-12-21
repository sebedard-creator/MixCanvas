export interface WaveformPeaks {
  leftMin: number[];
  leftMax: number[];
  leftRms: number[];
  rightMin: number[];
  rightMax: number[];
  rightRms: number[];
}

export interface ClipEqSettings {
  highPassHz: number;
  lowPassHz: number;
  peakHz?: number;       // 20 Hz to 20000 Hz (default 1000 Hz)
  peakGainDb?: number;   // -18 dB to +6 dB (default 0 dB)
  peakQ?: number;        // 0.1 to 10.0 (default 1.0)
  /* La seconde cloche. Facultative comme la première : `eq_settings` est du
     JSON, donc un projet antérieur se relit sans elle et sans migration. */
  peak2Hz?: number;      // 20 Hz to 20000 Hz (default 3000 Hz)
  peak2GainDb?: number;  // same range as the first bell
  peak2Q?: number;       // 0.1 to 10.0 (default 1.0)
  gainDb?: number;       // -Infinity / -48 dB to +12 dB (default 0 dB)
  enabled?: boolean;
}

/**
 * Ce qu'un clip est vis-à-vis du sidechain : rien, la source, ou un receveur.
 *
 * Trois états et non deux, parce que la clé faisait plonger tout ce qu'elle
 * recouvrait — impossible alors de garder une troisième piste intacte.
 */
export type SidechainRole = "none" | "key" | "ducked";

export interface TimelineInsertion {
  clipId: number;
  position: "before" | "after";
}

export interface TimelineClip {
  id: number;
  /** Référence opaque de session, conservée même sans waveform dans Undo. */
  mediaRevision?: string;
  libraryTrackId: number;
  fileName: string;
  filePath: string;
  lane: number;
  anchorBeat: number;
  tempoAnchorBeat: number;
  /** La vitesse native du morceau : la source du time-stretch. */
  bpm: number | null;
  /**
   * Le tempo que la courbe vise à l'ancre de ce clip, s'il en impose un.
   *
   * `null` — le cas ordinaire — veut dire « la vitesse du morceau », et le clip
   * joue à un pour un. Une valeur est une décision de mix : le clip est étiré
   * vers elle, sans que la bibliothèque soit touchée.
   */
  tempoTargetBpm: number | null;
  tempoMatchingEnabled: boolean;
  firstBeatMs: number | null;
  preRollBeats: number;
  durationBeats: number;
  visualStartBeat: number;
  visualEndBeat: number;
  trimStartBeats: number;
  trimEndBeats: number;
  isSidechainKey: boolean;
  /**
   * Ce clip plonge-t-il sous la clé de sidechain ? La clé faisait plonger tout
   * ce qu'elle recouvrait; on désigne désormais les receveurs un par un.
   */
  ducksUnderKey: boolean;
  /**
   * Coupé : le clip reste à sa place, avec son égalisation, son automation et
   * sa cuisson, mais ne sort plus — ni à la lecture, ni au bounce.
   */
  muted: boolean;
  /**
   * Bouclable : tant que c'est vrai, les deux poignées du clip cessent de
   * rogner et allongent la boucle. Le motif répété reste celui du rognage.
   */
  looping: boolean;
  /** De combien la boucle déborde avant le motif, en temps. */
  loopLeadBeats: number;
  /** De combien elle déborde après. */
  loopTailBeats: number;
  /** Laquelle des voix du morceau ce clip joue. */
  stem: "full" | "vocals" | "instrumental";
  /** Si le morceau a déjà été séparé : un clic instantané, ou deux minutes. */
  hasStems: boolean;
  /**
   * Si le **fichier cuit** de ce clip a déjà été séparé.
   *
   * Deux fichiers différents, donc deux drapeaux : un clip cuit joue son WAV,
   * effets compris, et la voix de sa source ne ressemble pas à ce qu'on entend.
   * C'est celui-ci qui dit si `VOX` bascule ou lance un rendu, dès que le clip
   * est cuit.
   */
  hasBakeStems: boolean;
  /**
   * Si ce clip joue un fichier cuit plutôt que sa source.
   *
   * Son égalisation et l'automation de sa voie sont alors **dans** le son. Les
   * commandes qui les règlent n'ont plus rien à régler sous lui.
   */
  isBaked: boolean;
  /**
   * Si le fichier cuit a disparu du disque.
   *
   * Le clip reste cuit — l'automation retirée doit rester récupérable — mais il
   * joue sa source. Une touche allumée qui n'applique rien est un mensonge
   * silencieux; celle-ci le dit.
   */
  bakeIsMissing: boolean;
  isMissing: boolean;
  needsAnalysis: boolean;
  waveform: WaveformPeaks | null;
  eqSettings?: ClipEqSettings;
}

export interface TimelinePanNode {
  id: number;
  lane: number;
  /** −1 hard left, 0 centre, +1 hard right. */
  value: number;
  beat: number;
  drawGroupId: number | null;
}

/** Un point de l'envoi d'un effet joué sur une voie, de 0 à 1. */
export interface TimelineReverbNode {
  id: number;
  lane: number;
  beat: number;
  value: number;
}

/** A committed edit. A playback failure does not roll back the snapshot. */
export interface TimelineEdit<T = TimelineSnapshot> {
  snapshot: T;
  playbackError: string | null;
  transport: TimelineTransportSnapshot | null;
}

export interface TimelineSnapshot {
  projectBpm: number;
  limiterEnabled: boolean;
  compressorEnabled: boolean;
  tempoPoints: TimelineTempoPoint[];
  lanes: TimelineLane[];
  clips: TimelineClip[];
  volumeNodes: TimelineVolumeNode[];
  panNodes: TimelinePanNode[];
  filterNodes: TimelineFilterNode[];
  /** L'envoi de reverb par voie, écrit en jouant. */
  reverbNodes: TimelineReverbNode[];
  /** L'envoi de flanger, de la même forme exactement. */
  flangerNodes: TimelineReverbNode[];
  /** Le dosage du bitcrush, de la même forme encore. */
  bitcrushNodes: TimelineReverbNode[];
  /** L'envoi de delay, dont la longueur suit le tempo. */
  delayNodes: TimelineReverbNode[];
  drawGroups: TimelineDrawGroup[];
}

export interface TimelineVolumeNode {
  id: number;
  lane: number;
  beat: number;
  gainDb: number | null;
  drawGroupId: number | null;
}

export interface TimelineDrawGroup {
  id: number;
  kind: "volume" | "pan";
  lane: number;
  startBeat: number;
  endBeat: number;
  shape: string;
  period: number;
}

export interface TimelineFilterNode {
  id: number;
  lane: number;
  beat: number;
  value: number;
  tension: number;
}

export interface TimelineTempoPoint {
  beat: number;
  bpm: number;
  clipId: number | null;
}

export interface TimelineLane {
  lane: number;
  isMuted: boolean;
  isSolo: boolean;
}

export interface TimelineTransportSnapshot {
  status: "paused" | "playing";
  positionBeat: number;
  meterLeft: number;
  meterRight: number;
  meterOverload: boolean;
  meterReduction: boolean;
}
