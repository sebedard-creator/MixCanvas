# Architecture de MixCanvas

## Distribution Windows x64 — 1.9.6 (2026-12-21)

La version est identique dans `package.json`, `src-tauri/tauri.conf.json`,
`Cargo.toml` et l’entrée `mixcanvas` de `Cargo.lock`. La compilation Tauri
`--no-bundle -f embed-resources -- --locked` produit le portable optimisé
sans installateur. Le fichier de contrôle SHA-256 accompagne l’exécutable.
Les notes de [1.9.6](release-notes/1.9.6.md) distinguent la migration de
la bibliothèque locale (schéma 42), SAVE (formats 2 et 3) et PACK (format 4).

## Session de référence v1 et précision du rendu — 2026-12-21

`src-tauri/tests/fixtures/session-v1.json` est un jeu d’essai, pas un
nouveau format de projet. Les valeurs attendues sont fixes, indépendantes
des sorties des deux implémentations. `scripts/check.ps1` exécute les
tests sans musique utilisateur, périphérique audio ni modèle de séparation.

- **Géométrie.** `src/lib/sessionReference.test.ts` et le module Rust
  `session_reference` lisent le même JSON. La durée d’un temps vaut
  60 / BPM à son début. Deux rampes (120 → 160 → 80) couvrent les deux
  sens de conversion, les débords partiels de boucles synchronisées et
  FREE et un clip FREE non bouclé. Les positions attendues s’appliquent
  aux bords du dessin, au transport et à chaque tour du plan de rendu.
- **Audio.** Dans une base en mémoire à 120 BPM, les quatre voies ont
  des fréquences distinctes par canal. A utilise une paire de stems
  synthétiques via `StemJob`, B joue à sa vitesse native de 90 BPM avec
  un Draw de volume, C passe par le vrai rendu BAKE, D porte une grille
  manuelle, un gain d’EQ et un Draw de pan. Le bus master est neutre.
  Les fichiers de test sont créés dans un répertoire temporaire unique.
- **Contrat.** Dix bounces WAV stéréo à 44,1 kHz couvrent création,
  duplication, coupe, deux Undo, deux Redo, SAVE, LOAD et PACK déplacé.
  On vérifie la grille, les médias lus, les automations et la sortie.
  La coupe du BAKE introduit deux raccords neutres sur C (au point de
  coupe et une trame avant) ; le test contrôle ces valeurs avant de
  comparer le reste de l’automation. Le signal calculé séparément admet
  deux unités PCM 16 bits pour le dither et les arrondis. Les comparaisons
  entre états qui doivent sonner pareil sont **exactes**, sans tolérance.

**Correction.** Une position juste inférieure à une trame entière en
`f64` peut donner une fraction de 1 en `f32`. À cette borne,
`audio/timeline.rs::cubic_interpolate` renvoie directement le deuxième
échantillon. Évaluer le polynôme à cette extrémité introduisait un arrondi
supplémentaire après la coupe. Les autres fractions, le choix des grains
WSOLA et le format des projets ne changent pas.

## PACK et relocalisation des projets sous Windows — 2026-12-21

**SAVE** continue d’écrire les formats 2 et 3. Les morceaux restent des
références et la sauvegarde gère les rendus dans **MixCanvas Files**.
**PACK** crée un instantané séparé au format 4 dans un dossier vide :
`Project.mixcanvas` et `Audio/`. Aucun changement du schéma SQLite 42.
Un ancien projet doit être ouvert avec ses médias accessibles avant PACK :
sans empreintes enregistrées, on ne peut pas valider une relocalisation.

- `pack_project` appelle `project::collect` sous le verrou de la bibliothèque.
  Les copies et les lectures de contrôle tournent ensuite sur un travailleur
  sans ce verrou. Les événements `pack-progress` comptent les fichiers.
  L’opération ne déplace pas le projet actif et ne modifie pas les originaux.
- `project/portable.rs` parcourt la bibliothèque entière, les stems de
  source et de BAKE et les cuissons des clips présents. Deux références
  identiques partagent une copie ; deux homonymes de dossiers différents
  gardent deux fichiers. Les noms d’affichage restent dans le projet.
  Les données d’UNBAKE restent attachées aux clips. L’historique d’annulation,
  les caches de travail et les modèles ne font pas partie du transfert.
- Chaque copie est numérotée, sans réencodage. Le flux passe par un tampon
  de 256 Kio. On compare les empreintes SHA-256 du flux et de sa relecture
  et on contrôle l’identité et la taille des copies. Le JSON est créé en
  dernier. Les gardes `PendingFile` utilisent une création exclusive et ne
  retirent à l’échec que les fichiers dont elles détiennent encore l’identité.
- **LOAD** vérifie la correspondance entre références et `mediaSha256`.
  Seuls les chemins relatifs générés sous `Audio/` sont admis, sans jonction
  ni lien sur le dossier audio ou ses fichiers. Toutes les empreintes sont
  vérifiées avant de suspendre le transport ou de modifier SQLite. En cas
  d’absence ou de différence, l’utilisateur peut désigner le dossier audio
  lui-même. Aucune recherche par nom, aucun repli sur un chemin historique.
  L’empreinte vérifie le contenu par rapport au projet, pas sa provenance.
- Les chemins résolus deviennent absolus dans la session de travail.
  La transaction reconstruit les pistes d’un PACK pour ne pas reprendre
  les caches d’un autre `Audio/000001.wav` passé au même endroit. Le projet
  repart avec un identifiant de brouillon local. SAVE protège le fichier
  emballé et écrit sous un autre nom ; il référence toujours les morceaux
  de la copie. Pour mettre à jour une copie transportable, refaire PACK.
  Sous Windows, la bibliothèque, le nettoyage et la comparaison des chemins
  de sauvegarde utilisent la même clé de casse et de séparateurs.

## Boucles visibles et index des Draw — 2026-12-21

`TimelinePanel` donne à `clipLoopTurns` le bord de la vue par rapport au
début du clip affiché, déplacement et poignées provisoires compris. Pour
un clip FREE, `clipSourceBeat` convertit séparément les deux bords sur
l’horloge du projet. La marge de 256 px de `waveformWindow` couvre les
192 px entre deux rendus. Deux pixels supplémentaires et les deux tours
voisins protègent les arrondis lors de la présélection ; le test final
réutilise exactement la fenêtre de la waveform.

`loopTurns` calcule les indices depuis le début du motif. Les clés, les
bords voisins et le rognage des tours incomplets ne dépendent pas du
défilement. Un tour visible reste entier, même si une partie dépasse de
l’écran. Les autres ne créent plus de composant `ClipWaveform`. En vue
d’ensemble, tous les tours restent dessinés si tout le clip est visible.
Le découpage audio Rust et la résolution des crêtes ne changent pas.

`indexAutomation` sépare les points manuels des points de Draw. Chaque
liste de volume ou de pan possède son propre index, mémorisé tant que le
tableau source ne change pas. Les groupes trient des références aux points,
sans modifier l’ordre enregistré. `nodesAcross` cherche par dichotomie les
deux voisins qui fixent les pentes aux bords. Le compactage SVG existant
ne s’applique qu’au dessin. L’édition et le moteur gardent tous les points.

## Import de dossiers et analyse par lot — 2026-12-21

Dans `library.rs`, `start_import` prend les clés de chemins déjà connues et
un ticket propre à la demande. `LibraryImport::inspect` explore les dossiers
et lit les tags et les formats sans garder le verrou de bibliothèque.
`finish_import` reprend le verrou, vérifie le ticket puis réutilise une seule
requête dans une transaction. `ON CONFLICT(path_key) DO NOTHING` tranche les
doublons apparus entre-temps. La liste est relue après le commit ; les tests
d’existence des fichiers de cette liste se font après libération du verrou.
Le coût SQL reste lié à la taille de la bibliothèque.

Changer de projet ou vider la session invalide les tickets en cours. Une
réponse tardive ne réactive pas l’ancienne session. Dans `App.tsx`, un dépôt
natif supplémentaire ne lance pas un import concurrent avant la mise à jour
des boutons. La lecture reste indépendante.

`run_analysis_batch` crée un `BatchAnalyzer` par lot. Il charge les deux
modèles RTen à la première piste valide, les réutilise après une inférence
réussie puis les libère à la fin du lot. Un échec de chargement ou d’inférence
autorise une nouvelle tentative à la piste suivante. Snap reste indépendant.
Les enveloppes d’attaques du repli ne sont calculées qu’en cas de besoin.
Les deux décodages restent distincts : les échantillons d’un MP3 à fort
niveau peuvent différer entre Rodio et Beat This. Le détecteur conserve sa
conversion mono à 22 050 Hz et la grille reste en version 3. En développement
seulement, Cargo optimise aussi la dépendance existante `rubato`.

## Carte de tempo et suivi de lecture — 2026-12-21

Dans `tempo.rs`, après tri et dédoublonnage des cibles, la construction
avance dans les segments une seule fois. Chaque temps entier de la table
associe ses secondes cumulées et son BPM. La table reste plafonnée à
100 001 entrées, origine comprise. Le coût supplémentaire est de 8 octets
par entrée pour le BPM ; les clones partagent les cibles et la table via
`Arc`. Les secondes se cherchent par dichotomie. Les calculs de durée et
la règle musicale restent inchangés : le tempo ne varie pas entre deux temps.

`timeline::snapshot_with_tempo` fournit la carte qui a servi à projeter
les clips libres. Le plan de rendu réutilise directement cette carte.
`with_playback_timing` prend la carte et la fin du mix en cours dans
`TimelinePlaybackEngine` pour le suivi à 50 ms, les sauts et la pause.
Tant que la file joue, ces lectures ne consultent pas SQLite. Une nouvelle
file remplace les deux valeurs ensemble. À l’arrêt ou sans file active, le
lecteur en cache peut être périmé : on relit le projet sous le verrou de
bibliothèque, puis on revérifie si Play a démarré entre-temps. Aucun verrou
du moteur ni du transport n’est gardé en attendant la bibliothèque.

Chaque source de mix possède son propre `TempoCursor` pour les effets.
Entre deux temps, une comparaison de trames suffit. Autour de la frontière,
le curseur revient à la conversion secondes → beat utilisée en accès direct,
pour ne pas avancer ou retarder le changement d’une trame par arrondi.
Un saut ou une nouvelle source réinitialise le curseur. Les grains WSOLA
gardent leur position fractionnaire. Aucun changement de format de projet.

## Préparation des raccords audio — 2026-12-21

En lecture Rodio, `queue_cached` affecte à chaque source un `LookAhead`
(`audio/timeline/prefetch.rs`). Le moteur partage un seul fil de préparation
entre ses plans, distinct du fil de fermeture. Toutes les 128 trames et aux
débuts de clips, le rendu récupère les réponses disponibles et anticipe les
départs des 500 prochaines millisecondes. Huit occurrences au plus dans la
fenêtre ; canaux de requêtes et de réponses bornés à huit places chacun.
Les chemins sont partagés par `Arc<str>`. Aucun appel bloquant à la file.

Le fil ouvre le fichier, positionne le décodeur au début source du clip
(trim, tempo libre ou synchronisé) et amorce la fenêtre PCM sur 2 048 trames
source. Au départ, la piste et la clé sidechain utilisent le même mécanisme.
Le masque audible est lu une fois par trame ; un lecteur préparé mais muet
au départ est écarté. Une réactivation peut ainsi repartir près du curseur.
Un saut invalide la génération et vide la fenêtre. Chaque nouveau plan
possède son propre canal de retour. Une réponse périmée ne peut pas être
adoptée, même si son ouverture disque était déjà en cours.

Le premier clip, la destination d’un saut ou un raccord sans lecteur prêt
peuvent encore ouvrir un fichier directement. Le décodage en cours de clip
reste en flux. Un échec spéculatif laisse une chance à l’ouverture normale.
Si la lecture échoue réellement, le fil audio transmet le chemin (une alerte
en attente par source). Le suivi du transport le remonte à React via
`timeline-read-warning`, hors du verrou du moteur. Bounce et bake conservent
leur vérification synchrone des erreurs. Aucun changement au rack d’effets.

## Durée de vie des lecteurs de la timeline — 2026-12-21

Un clip du plan de rendu correspond à une occurrence, y compris chaque
tour d’une boucle. Le plan reste en mémoire pour permettre les sauts.
En revanche, le décodeur, le fichier et la fenêtre PCM (`PcmWindow`)
ne doivent pas y rester après la lecture de l’occurrence.

Dans `audio/timeline.rs`, `TimelineMixSource` ajoute les clips au début
de la trame et retire ceux qui finissent après avoir livré le canal droit.
Il n’est pas nécessaire de demander une trame de plus : même la dernière
occurrence rend son lecteur. Les clips qui se chevauchent restent indépendants.
Le repositionnement réinitialise les lecteurs, les grains et l’EQ ; le retour
sur un clip ouvre un lecteur neuf. Les queues d’effets sont indépendantes.

- Lecture Rodio : le moteur crée un seul fil de fermeture avant la mise
  en lecture et partage sa file avec les sources successives. Fin de clip,
  saut ou remplacement du mix lui transmettent les lecteurs par `try_send`.
  La file contient au plus huit lecteurs en attente, en plus de celui en
  cours de fermeture. Si elle est pleine ou déconnectée, le lecteur est
  détruit localement : pas d’attente de place ni d’accumulation sans limite,
  mais une fermeture peut alors coûter du temps sur le fil audio.
- Bounce et bake : le rendu hors ligne ferme directement chaque lecteur.
  Le clip conserve l’erreur d’ouverture ou de lecture pour que
  `check_read_errors` puisse encore refuser un export incomplet.

Ces bornes concernent les lecteurs, pas le nombre de clips décrits dans
le plan, les données graphiques ni le coût d’ouverture d’un nouveau fichier.

## Navigation horizontale : cycle du glissement — 2026-12-21

`TimelinePanel` garde une instance de `TimelineNavigator` par panneau.
La barre capture le pointeur du bouton principal. Elle traite elle-même
les mouvements et le relâchement, même hors de ses limites. Seul le
`blur` de la fenêtre est écouté globalement, pendant le geste.
Annulation, perte de capture ou de focus, mouvement sans bouton enfoncé
et démontage libèrent la capture et annulent les demandes non envoyées.
Une commande déjà transmise au moteur peut aller à son terme.

L’appui demande la position immédiatement. Les mouvements sont regroupés
par image : une seule commande de déplacement en cours, une seule cible
en attente. Le relâchement prend sa propre coordonnée sans attendre
l’image suivante ni répéter la dernière cible envoyée. La perte de capture
qui suit normalement le relâchement n’efface pas cette cible. Un nouveau
clic dans la règle ou la timeline remplace une cible encore en attente.
`App.seekTimeline` consulte `liveTransport.read()` pour ne pas redémarrer
l’autoplay si la commande précédente a lancé la lecture avant le rendu React.

## Beatgrid Editor : réponses tardives — 2026-12-21

`BeatgridRequests` associe un ticket unique à chaque requête (identifiant
de piste, chemin et opération). Même en rouvrant le même fichier, seule
la requête active peut appliquer son résultat, afficher son erreur ou
libérer son indicateur. L’invalidation est locale : elle n’interrompt pas
un décodage Rust déjà lancé et n’écrit rien dans la bibliothèque.

Dans `BeatgridEditor.tsx`, Tap 1 et Snap partagent les champs de grille.
Un nouveau Tap 1 peut remplacer un Snap en cours. Clear, saisie manuelle,
capture de position et Restore Automatic invalident la demande précédente
et effacent la série. Un changement de piste, de grille enregistrée ou
la fermeture invalident aussi le ticket. Save et Reanalyze attendent
la fin de la demande active. L’horloge source reste celle de la préécoute,
à vitesse normale comme à demi-vitesse.

Dans `App.tsx`, le chargement en pause a son propre ticket, distinct des
écritures de grille. `loadGridPreview` vérifie la validité après le chargement
et après la lecture du transport. Le nettoyage de l’effet libère l’interface
même si aucune autre piste n’est ouverte. La barre d’espace ne relance
pas une seconde préécoute pendant le chargement.

## Vue d’ensemble et suivi du playhead — 2026-12-21

`timelineContentLayout` et `timelineOriginPx` donnent la position du beat
zéro dans la fenêtre. La règle et les voies ont la largeur musicale exacte,
sans minimum CSS qui les étirerait dans la marge droite. Les waveforms et
`visibleBeatRange` partent du même bord gauche en pixels de contenu.
Le volume, le panoramique, leurs Draw, les filtres et les régions Mix FX
partagent ainsi la même plage visible.

Lorsque le mix tient dans la fenêtre, égalité comprise, cette origine
vaut la moitié de la largeur restante. `paintView` déplace le trait selon
`origine + beat de lecture × pixels par beat`, indépendamment d’un
défilement manuel. Avancer dans cette vue fixe ne redemande pas un
rendu React tous les 192 px. Lorsque le mix déborde, le trait reprend
son centrage CSS et le contenu défile par `translateX`. Les changements
de géométrie sont appliqués dans le même `useLayoutEffect` avant peinture.

## Couverture des waveforms pendant le suivi — 2026-12-21

`waveformWindow.ts` calcule les deux bords de la tranche à partir
du même bloc de 256 px, dans les coordonnées du clip ou du tour de
boucle. Pour un bloc commençant en `x`, la tranche va de `x − 256`
à `x + ceil(largeur visible) + 512`, dans les limites du clip.
Elle couvre ainsi toutes les positions possibles dans le bloc, plus
256 px de chaque côté. L’ancien calcul pouvait perdre presque toute
la marge droite en arrondissant l’origine vers la gauche.

Hors extrémités, le dessin mesure au plus la largeur visible arrondie
au pixel supérieur plus 768 px ; il ne change qu’une fois par bloc.
Le seuil de rendu de `TimelinePanel` reste à 192 px, partagé avec les
tests via `timelineZoom.ts`. Le niveau de détail reste celui du clip
entier. À la fin d’un clip de largeur fractionnaire, `ClipWaveform`
arrondit la largeur du bitmap et sa largeur CSS au même pixel supérieur ;
le conteneur du tour masque la fraction excédentaire.

## Fermeture du Clip EQ et annulation — 2026-12-21

`ClipEqModal.tsx` crée une `ClipEqSession` par ouverture. Les curseurs
et le graphique réagissent localement ; après 200 ms sans changement,
le dernier jeu de paramètres part vers `save_clip_eq`. Une seule
écriture peut être en vol. Les gestes suivants remplacent la valeur en
attente plutôt que de former une file de commandes.

La croix, le fond et **Close** empruntent le même chemin : lire aussi
le gain tapé s’il est valide, arrêter le minuteur, attendre la commande
en cours et envoyer aussitôt le réglage final s’il reste à écrire.
Le dialogue reste ouvert pendant la confirmation. En cas d’échec,
on peut réessayer ou abandonner uniquement la partie non enregistrée.
Une erreur de lecture audio après validation ne défait pas l’écriture.

Dans `timeline.rs`, la mise à jour SQLite et la relecture du seul champ
`eq_settings` sont transactionnelles. Un clip absent ou un réglage illisible
annule l’écriture. Pour cette commande, `TimelineEdit<ClipEqSettings>`
transmet le réglage confirmé dans `snapshot`, sans clips ni waveforms.
En lecture, `edit_with_playback` actualise toujours le plan audio et signale
un éventuel arrêt dans la même réponse. En pause, aucune reconstruction
du plan n’est nécessaire. `App.tsx` applique le réglage à la
timeline courante à la fermeture. Aucune relecture systématique et
aucun rendu complet de la timeline à chaque mouvement. Une relecture
d’arrière-plan commencée avant une écriture confirmée est renouvelée
si sa réponse arrive trop tard. L’historique compare l’EQ final à
celui de l’ouverture : une seule étape Undo si différent, sinon aucune.

## Saut volontaire et mémoire des effets — 2026-12-21

Dans `audio/timeline.rs`, `seek_if_current` signale un saut volontaire
à la source en file par un indicateur à usage unique (`jump_requested`).
`TimelineMixSource::try_seek` vide alors les retours partagés **avant**
le premier échantillon de destination, sans attendre le retour de Rodio.
Si aucune source ne peut recevoir le saut (préécoute, plan périmé ou
file terminée), le moteur vide lui-même ces retours.

Le repositionnement réinitialise la mémoire des EQ, des filtres, de la
coloration du master, des envois et du bitcrusher. Le filtre part de la
valeur automatisée à destination. Dès la première image stéréo, les
envois enregistrés, les pads encore tenus et la gomme s’appliquent
normalement. Relâcher un pad ou reconstruire le mix après une édition
en lecture ne déclenche pas le signal de saut : les traînes restent audibles.

Dans `lib.rs`, `replace_timeline_session` suspend la sortie et empêche
une reprise pendant l’ouverture ou l’effacement d’une session. Après
réussite seulement, `discard_mix` abandonne la source en cache et son
rack, même à fréquence identique. Le moteur et `App.tsx` remettent
alors le transport à zéro.

## Silence entre deux nœuds de volume — 2026-12-21

La valeur SQL `NULL` représente −∞ dB (`None` en Rust). Entre deux
nœuds à −∞, `timeline::volume_segment_db` renvoie `None` sur tout le
segment : le gain de la voie et le trim après BAKE valent exactement zéro.
Une valeur numérique de −60 dB reste un gain de 0,001 en lecture normale.
Avec une seule borne à −∞, le fondu garde sa pente en dB vers −60 dB
et atteint zéro sur le nœud. Les fondus entre niveaux finis ne changent pas.

Le moteur de lecture, le bounce, les points ajoutés ou déplacés lors
d’une insertion et les bornes de découpe d’un BAKE utilisent le même
calcul. Les règles d’arrondi de l’éditeur sont inchangées. À gain nul,
Crush mémorise tout de suite le silence pour ne pas prolonger un ancien
échantillon dans la voie et ses départs. Les retours d’effets déjà
alimentés continuent de décroître. Le dither du WAV 16 bits reste actif.
Aucune migration ni réécriture des fichiers audio existants.

## Édition en lecture : silence, arrêt et historique — 2026-12-21

Dans `timeline::render_plan`, un clip muet contribue à la carte de tempo
et à la durée, mais sa source n’est pas requise pour jouer. Une timeline
non vide dont tous les clips sont muets donne un plan sans voix, de durée
positive. Le lecteur peut y démarrer, avancer et se repositionner. Il
utilise alors des retours d’effets vierges pour éviter qu’un ancien écho
survive à la coupure. Le bounce exige toujours un clip non muet. Retirer
le dernier clip, au contraire, arrête la lecture au beat zéro.

Les commandes d’édition de la timeline, y compris Undo/Redo, retournent
`TimelineEdit` : l’état enregistré (`snapshot`), le transport s’il a changé
et une éventuelle erreur de lecture (`playbackError`). Ces deux dernières
valeurs ne sont ni enregistrées dans le projet ni empilées dans l’historique.
Une commande rejetée avant l’écriture ne consomme aucun niveau d’annulation.

`edit_timeline` et Play prennent les verrous dans le même ordre :
bibliothèque, moteur, transport. La lecture audio par échantillon n’en
dépend pas. Le lecteur convertit la position en beats avec la carte du
mix en cours, puis retrouve ce beat dans le nouveau plan. Si le plan ou
la remise en lecture échoue après écriture, le moteur abandonne la file,
le cache et les retours, et le transport se met en pause dans les limites
du projet. L’interface affiche la modification et l’erreur ensemble.
Mute/Solo des voies, COMP et LIMIT passent par `edit_mix_control` :
leurs atomiques ne demandent pas de reconstruire le mix.

Une interrogation périodique du transport n’est appliquée que si son
instantané de départ est encore courant. Une ancienne réponse ne peut
donc pas relancer l’indicateur Play après l’arrêt du lecteur.

## Reprise après édition des Mix FX — 2026-12-21

Dans `audio/timeline.rs`, le moteur prépare les courbes et compare le
cache à partir de la même liste, `effect_curves`. La signature contient
une empreinte du mix et quatre empreintes distinctes : reverb, flanger,
bitcrush, delay. Chacune tient compte du nombre de points, de leur ordre,
de la voie, du beat et de la valeur. L’identifiant SQLite ne produit pas
de son : recréer les mêmes points avec d’autres identifiants ne suffit
pas à invalider le cache.

À chaque Play, `update_cache` vérifie cette signature et la fréquence de
sortie. Une reprise sans modification réutilise la source préparée. Une
édition en pause, y compris par Undo/Redo, prend effet à la reprise.
Le calcul de la signature ne se fait ni par échantillon ni à chaque
appui sur un pad. Les masques des touches et de la gomme, Mute/Solo et
les interrupteurs master restent partagés avec la source en lecture.

La mémoire des effets est partagée par famille entre toutes les voies.
Après une édition en pause, la reprise vide le retour de la famille
modifiée, sans couper ceux des autres familles. Modifier Crush vide
les trois retours : cet insert est en amont de tous les départs. Le
moteur ne rejoue pas le passé pour reconstituer les queues. Pendant la
lecture, écrire une passe au relâchement conserve les queues en cours ;
un déplacement volontaire de la tête de lecture les vide toutes.
Aucun changement de schéma ni du format de projet.

## Sidechain : routage par clip — 2026-12-21

À chaque image stéréo, `audio/timeline.rs::render_frame` relève les rôles
des clips actifs après Mute/Solo. Les clips muets sont déjà absents du plan.
La clé joue normalement tant qu’aucun clip Duck n’est actif sur une voie
audible. Pendant le recouvrement, elle alimente uniquement le détecteur ;
un receveur dont le fichier est silencieux reste un receveur. Le filtre et
le bitcrush de la clé continuent d’avancer sans envoyer de résidu au mix.

La clé est lue une fois par canal. Son niveau et son panoramique pilotent
la profondeur d’une même enveloppe pour les deux canaux et tous les clips
Duck. Le détecteur est remis à zéro hors recouvrement et se règle sur le
tempo dès la première image active, même entre deux rafraîchissements.
Aucune allocation ni lecture supplémentaire du fichier clé dans cette étape.

La réduction s’applique à la contribution de la voie après le bitcrush,
avant la somme sèche et les départs de reverb, flanger et delay. Exception :
si le raccord toléré sur une même voie juxtapose brièvement deux rôles,
seul le clip Duck est atténué avant leur addition et les inserts communs.
Les retours déjà en cours ne repassent pas par le Duck. Les traitements
master restent communs : le compresseur et le limiteur peuvent toujours
réagir à la somme. Lecture et bounce utilisent le même moteur.

## Split : Mute, sidechain et tempo — 2026-12-21

Dans `timeline::split_timeline_clip`, la moitié gauche conserve son
identifiant. La droite est créée par `INSERT … SELECT` avant le rognage
de la gauche, dans la même transaction. Elle hérite du Mute du clip
(`muted`), de l’EQ, du stem et du rôle Duck. Les deux Mute sont ensuite
indépendants. La clé de sidechain est exclusive et reste à gauche. Ni le
Mute ni le Solo de la voie ne sont copiés dans les clips. Le plan audio
omet les clips muets mais les compte pour la durée et la carte de tempo.

Avant la coupe, le moteur lit la carte de tempo. Le marqueur actif reste
sur la moitié qui le contient, à droite s’il tombe sur la coupe. L’autre
moitié reçoit un marqueur sur la courbe existante, au beat de coupe ou
au beat entier libre le plus proche dans cette moitié. En l’absence de
beat libre, le raccord conserve le BPM de la courbe. Si ce BPM est déjà
celui de la source, la cible reste implicite. Le BPM de la bibliothèque
ne change pas. Cette nouvelle cible est indépendante : ce n’est pas un
lien permanent avec les deux marqueurs qui définissaient la rampe.

À beat égal, la carte donne priorité à l’identifiant de clip le plus
récent. Une cible déjà masquée par une autre piste reste donc attachée
à l’identifiant d’origine pour ne pas redevenir prioritaire. Les clips
FREE restent exclus de la carte. La transaction valide la disposition
avant publication. Undo/Redo et les projets réutilisent les colonnes
existantes, sans migration.

## UNBAKE : périmètre de restauration et Draw — 2026-12-21

**Audio et édition.** Le WAV peut inclure jusqu’à huit secondes de marge
source à chaque extrémité. Dans `timeline/bake_automation.rs`, seule la
partie visible de la voie est sauvegardée et remise au repos. UNBAKE
intersecte cette plage avec le clip actuel et vérifie les voisins sur
la même voie avant de remplacer volume, pan et filtre. Les éditions
postérieures dans la partie restaurée sont remplacées, celles faites en
dehors restent en place. Une copie sans automation conserve sa plage vide.

**Draw.** Les listes historiques de valeurs de `clip_bakes.removed` ne
changent pas. Le champ optionnel `draws` enregistre le type, la forme,
la période, les bornes et les beats des points de chaque groupe. Les
positions sont translatées avec le clip. Les identifiants SQL sont locaux :
la restauration en crée de nouveaux et rattache les points par type et beat,
jamais par simple inclusion dans le rectangle du Draw. Un point manuel
intercalé reste manuel. Un trait traversant la zone remplacée est scindé :
les portions conservées ont chacune leur propre cible pour Delete Draw.
Leurs points gardent leurs identifiants, positions et valeurs.

**Coupe.** Les deux clips partagent le WAV mais pas la plage à restaurer.
La moitié gauche exclut le beat de coupe (`exclusiveEnd`), la droite
l’inclut. Dans les données actives et sauvegardées, des points de raccord
préservent la valeur de la courbe à la coupe et une image à 44,1 kHz
avant celle-ci, sans remplacer un point existant. L’interpolation tient
compte de la carte de tempo. Cela évite qu’une rampe de gain ou de pan se
prolonge dans la moitié restée cuite. Pour un filtre à tension non nulle,
la subdivision n’est pas une garantie d’identité de la courbe entière.

**Compatibilité.** Aucun changement de schéma. Les projets et l’historique
transportent le JSON existant. Les anciens BAKE restent lisibles et leur
plage est limitée au clip actuel, mais les liens Draw absents ne peuvent
pas être déduits des valeurs. L’écriture des groupes, des points et de
l’état du clip reste dans une transaction SQLite, validée après relecture.

## BAKE : niveau, panoramique et EQ — 2026-12-21

**Prélèvement.** `timeline::bake_inputs` prépare un seul clip à son tempo
source. Le rendu contient le signal choisi (morceau ou stem), l’EQ du clip,
le filtre, le volume et le panoramique de la voie. Le changement de tempo
du projet, le sidechain, les effets joués et le bus master restent en aval.
Les modifications de tempo ultérieures ne sont pas imprimées dans le WAV.

**Fichier de travail.** `audio::bounce::render_bake` lit la même source que le
transport, à partir de la première image du clip. Le WAV stéréo 44,1 kHz
est écrit en flottant 32 bits, sans normalisation, dither, limiteur ni borne
du moniteur. Le fichier peut donc dépasser 0 dBFS avant le master. Il coûte
8 octets par image au lieu de 4 ; la limite RIFF reste de 4 Gio. Création
exclusive par `PendingWav`, vérification de la longueur et du décodeur,
puis publication sous les protections du point 08. Les exports WAV 16 bits
et MP3 ne changent pas.

**Retour dans le mix.** Les nouveaux BAKE portent un objet optionnel
`printed` dans le JSON `clip_bakes.removed` : EQ original et décalage
source non arrondi en millisecondes. Le clip repart sans EQ actif.
`printed_stereo` suit le média effectivement lu (WAV ou stem issu du WAV),
y compris sur les répétitions et dans la signature du cache de lecture.
Un ancien BAKE sans cet objet garde sa loi de lecture. Si le WAV manque,
la source de secours n’est pas traitée comme un signal déjà imprimé.

- La ligne reste à −4 dB pour ne pas imposer une rampe de 4 dB à un clip
  brut qui partage le même nœud. Sur le signal imprimé, seul l’écart au
  repos agit : −4 dB affichés → gain unitaire ; −6 → −2 dB ; −∞ → silence.
- Le panoramique ordinaire à puissance constante reste celui des sources
  brutes. Après impression, une balance stéréo laisse les deux canaux à
  l’unité au centre et atténue le côté opposé selon un quart de cosinus.
  Les deux canaux utilisent les mêmes commandes calculées une fois par image.
- UNBAKE récupère l’EQ original, même si aucun EQ n’était présent. Les
  réglages ajoutés sur le rendu sont remplacés. Une copie hérite de l’EQ
  enfoui et du décalage, sans récupérer l’automation de la voie d’origine.
  Undo/Redo et les projets conservent le JSON, sans migration du schéma.

Les comparaisons de `audio/bake_tests.rs` portent sur les échantillons
des deux canaux. Elles ne garantissent pas l’identité de tous les signaux
après étirement : appliquer un filtre avant et après un changement de
tempo n’est pas mathématiquement équivalent. Pour les groupes Draw et la
marge lors d’UNBAKE, voir la section précédente (audit 10).

## Analyse et rendus asynchrones — 2026-12-21

### Garder le dernier résultat utilisable

- « Analyzing » est un état de la fenêtre, jamais une promesse écrite en
  base. À l’ouverture, une ancienne mention laissée par une interruption
  redevient « analyzed » si une grille existe, sinon « not_analyzed ».
- Dans `library.rs`, `save_analysis` remplace les temps, la waveform et les
  valeurs automatiques dans une même transaction. Pour un morceau placé,
  `validate_clip_layout` vérifie la géométrie avec la grille effective de
  session. Un chevauchement, un clip devenu illisible ou un échec d’écriture
  annule le remplacement. Ni la correction manuelle ni la grille figée du
  projet ne sont remplacées par l’analyse.
- `analysis_version` reste celle de la dernière réussite. En cas d’échec,
  une transaction distincte note `analysis_error` et la version tentée dans
  `analysis_failures` (table additive, SQLite 42). Une réussite les efface.
  `lastAttemptVersion` évite les relances en boucle au démarrage. Une mise à
  niveau interrompue avant publication reste éligible ; une tentative échouée
  peut être relancée manuellement. Aucun changement de format de projet.

### À qui appartient le résultat ?

- `jobs.rs` garde dans `temp.pending_jobs` un ticket par opération et par
  identifiant. Le dernier émis l’emporte. Les suppressions et révisions
  de piste ou de clip invalident les tickets concernés, même en cas de
  réutilisation d’un ID. Ouverture, changement de projet à la sauvegarde
  et restauration de l’historique les invalident dans leur transaction.
  En cas de rollback, les tickets précédents restent valables. Aucun ne
  survit à la fermeture de la connexion.
- Les lots réservent leurs tickets avant de lancer le travailleur. Pour
  chaque fichier, le calcul vérifie l’identité physique, la longueur et
  la date de modification entre le début de la lecture et la publication.
  Ce n’est pas une empreinte du contenu. Un résultat périmé est ignoré,
  même en cas d’erreur. Le remplissage des waveforms ne remplace pas une
  waveform déjà enregistrée.
- Analyse et préparation des waveforms se partagent un verrou de décodage
  par fichier sur des travailleurs bloquants. Ni le verrou de bibliothèque
  ni celui du moteur audio ne sont détenus pendant ce décodage. Invalider
  un travail empêche sa publication, sans interrompre le décodeur en cours.
- BAKE recalcule ses entrées avant publication : clip, source réellement
  rendue, portion utilisée, EQ, volume, panoramique, filtres et automation à
  retirer. L’insertion du rendu et le retrait de l’automation sont atomiques.
  Si la validation échoue, `PendingWav` tente de retirer uniquement son propre
  WAV non publié. Le traitement sonore de BAKE ne change pas ici.
- Dans `App.tsx`, les événements d’analyse portent l’identifiant du lot et
  ne remplacent qu’une ligne de même ID et de même chemin. Un changement
  de session rend caducs les retours de l’ancien lot. Les raccourcis
  d’historique respectent les éditions en attente et le lot actif.

## Grille de projet et analyse locale — 2026-12-21

Le fichier `.mixcanvas` contient déjà l’analyse, les corrections manuelles
et la durée. Les formats 2 et 3 restent inchangés. Les tempos sont en BPM ;
`durationMs`, `firstBeatMs` et `manualFirstBeatMs` sont en millisecondes.
Les trims restent en beats source, les ancres en beats projet. Une cible de
tempo est indépendante du BPM source.

Le schéma SQLite 42 ajoute `project_grids`, une ligne par grille complète
de la session enregistrée. La migration 41 → 42 crée la table vide sans
réinterpréter le mix en cours. Les anciennes versions limitées au schéma 41
ne peuvent pas ouvrir la base migrée. Conserver une copie de `MixCanvas Files`
avant le premier lancement pour permettre un retour arrière.

- `project::apply` remplace les grilles de session dans la transaction
  d’ouverture, même pour un chemin déjà connu. Il garde l’analyse locale
  de ce morceau dans `library_tracks`. Les corrections manuelles du fichier
  restent prioritaires. Une piste sans grille complète reste analysable.
- `library.rs` installe par connexion la vue `session_tracks`. Le calcul des
  positions, le transport, le bounce, les éditions de clips, la liste des
  morceaux et `project::collect` lisent les mêmes valeurs. Une réanalyse
  locale, même après redémarrage, ne remplace pas la grille enregistrée.
  La vue expose séparément le résultat local au Beatgrid Editor.
- **Restore Automatic** charge les valeurs locales dans les champs. **Save**
  valide le choix pour la session, sans changer la durée source. Enregistrer
  les mêmes valeurs à la main a le même effet. La validation géométrique
  reste dans la transaction de `with_grid_edit`. Le fichier sur disque
  n’est modifié que par une sauvegarde de projet.
- `media::MediaProject::save` appelle `project::pin_new_grids` pour les
  nouveaux morceaux, y compris lors d’une sauvegarde au même chemin. La
  transaction de publication protège à la fois les chemins et ces grilles.
- À l’ouverture, les valeurs de grille des clips et leurs cibles sont
  contrôlées avant validation SQL. `timeline::validate_clip_layout` vérifie
  les bornes et les chevauchements. Les trims qui ne laissent plus d’audio
  sur un clip analysé sont refusés. Le snapshot vérifié est retourné à
  l’interface ; un échec annule aussi les changements d’historique.

## Sauvegarde du projet et des WAV — 2026-12-21

`save_project` et `load_project` prennent les verrous bibliothèque puis médias
dans cet ordre. Après suspension du transport pour un changement de dossier,
la sauvegarde vérifie que le projet de départ est toujours actif. Son identité
ne change qu’au retour réussi de `MediaProject::save`. Le chemin de sortie doit
se terminer par `.mixcanvas` pour ne pas écrire le JSON à la place d’un WAV.

Dans `media.rs`, `relocate_project_media` lit, dans une transaction SQLite,
les chemins des stems et des BAKE, actifs ou gardés pour Undo/Redo. Au même
chemin, il vérifie les rendus sans les recopier. Pour un nouveau projet, il
copie chaque chemin source distinct dans le nouveau dossier, même depuis
Scratch ou un ancien brouillon. Les morceaux de la Library ne sont pas
embarqués. L’historique reste propre à la session : il suit les rendus lors du
Save As mais ne fait pas partie du JSON.

La garde `PendingWav`, commune avec `audio/stems.rs`, crée le fichier en
exclusivité. La copie est synchronisée et contrôlée par taille et identité,
sans décoder ou réencoder l’audio. Toute collision bloque l’opération. Les
lignes SQL sont mises à jour puis relues avant que `project::write_to` ne
sérialise les chemins provisoires et remplace le projet par renommage.

- Avant le renommage, toute erreur annule les changements SQL. Les gardes
  tentent d’effacer seulement les copies qu’elles possèdent encore.
- Après le renommage, le fichier publié possède ses WAV. Si le COMMIT
  échoue, les deux jeux de médias sont conservés et l’erreur invite à rouvrir
  le fichier indiqué. Le système de fichiers et SQLite ne forment pas une
  transaction unique. Un arrêt brutal peut laisser des copies inutilisées.
- Après succès des deux écritures, seuls les WAV transférés depuis le
  brouillon privé courant et encore identifiables sont candidats au retrait.
  Un chemin encore utilisé, par exemple comme morceau importé, reste en place.
  Aucun autre projet ni ancien brouillon n’est nettoyé. La première sauvegarde
  demande donc temporairement la place nécessaire aux copies.

## Remove Track et historique — 2026-12-20

Le menu de Library désactive le retrait si la timeline contient le morceau,
même muet. La commande `remove_library_track` reçoit l’identifiant et le
chemin vus par l’utilisateur. Dans `LibraryStore::remove_track`, le
`DELETE` exige que les deux correspondent et qu’aucun clip n’utilise le
morceau. Cette condition évite la cascade SQLite, y compris si la timeline
change après l’ouverture du menu. Le retrait, l’invalidation des révisions
temporaires de ce morceau et la lecture de la nouvelle liste sont dans la
même transaction. Un réimport ne réactive pas les anciennes révisions.

Les piles contiennent des états complets. Dans chaque sens, la première
entrée qui dépend du morceau retiré et celles au-delà deviennent inaccessibles :
les sauter serait annuler plusieurs gestes d’un coup. L’interface annonce
le nombre total avant confirmation et ne coupe ces branches qu’après succès.
Les états encore accessibles et les autres médias référencés sont conservés.
Sans entrée concernée, le retrait ne change pas les piles.

`UndoRedoHistory.restore` consulte la cible sans la retirer avant la réponse
de Rust. Un échec de transaction ne consomme donc aucun geste. Si seule la
reprise audio échoue après validation, `restore_timeline_snapshot` renvoie
l’état validé avec une erreur de lecture distincte. Les piles suivent cet état.
L’interface évite de lancer un retrait ou une restauration pendant une édition
de la timeline en cours. Le format des projets et le schéma restent inchangés.

## Undo / Redo : retrouver le bon rendu — 2026-12-20

Le numéro d’un clip SQLite peut resservir. Pour la durée de la session,
`media_history.rs` donne une identité à chaque insertion et conserve dans
des tables SQLite temporaires les révisions de ses médias. Le champ
`mediaRevision` de chaque clip est la clé opaque que les piles JavaScript
conservent, même quand elles retirent `waveform`. Il n’est pas écrit dans le
projet. Ni le format des fichiers ni le schéma persistant ne changent.

Un changement dans `clip_bakes` ou `clip_stems` invalide la révision active.
Au prochain instantané, SQLite enregistre les chemins, les décalages source,
l’origine brute/cuite, les crêtes binaires et l’automation retirée par BAKE.
Les réglages sans changement de média partagent la révision. Les nouveaux
WAV de BAKE portent un UUID ; Undo ne copie ni ne recalcule l’audio.

`restore_snapshot` vérifie la révision, le numéro de clip, le morceau et son
chemin source. Dans la transaction de la timeline, il restitue exactement
les médias de la révision cible, y compris une absence de BAKE ou de stems.
L’automation enfouie est déjà à la bonne position : pas de seconde translation.
Une référence inconnue ou incompatible annule la transaction. La validation
renvoie l’état relu, avec les waveforms, avant de valider les écritures.

Les chemins historiques participent à la protection du bounce et du nettoyage,
ainsi qu’au transfert des médias lors d’une sauvegarde. Une branche abandonnée
ou la limite de 50 gestes libère les références écartées si elles ne sont plus
dans les piles ou la timeline. Seules les données temporaires sont retirées :
un projet fermé peut encore avoir besoin du WAV. Ouvrir un projet ou vider
la bibliothèque réinitialise l’historique ; vider la timeline seule reste
annulable. À la fermeture, les révisions sont relâchées avant le nettoyage
habituel du brouillon privé.

## VOX / MUS : une paire par rendu — 2026-12-20

Le numéro de clip SQLite peut resservir. Dans `audio/stems.rs`, VOX et MUS
partagent désormais un UUID de rendu dans leurs noms :
`clip-<id>[-baked]-<UUID> [vocals].wav` et son pendant `[instrumental]`.
Chaque WAV est créé exclusivement, écrit et synchronisé sur disque. Aucun
ancien fichier n’est renommé ou remplacé. Une sauvegarde ou un autre clip
peut encore le désigner. Les anciens noms restent lisibles.

`stem_job.rs` prépare le travail sous le verrou de la bibliothèque, puis
le libère pendant le calcul. Un ticket temporaire SQLite par clip est
invalidé par sa suppression, une nouvelle demande ou un changement de
morceau, de rognage ou de voix. Ce ticket distingue même deux insertions
identiques avec le même numéro. À la fin, le programme compare le dossier
du projet, le morceau, la fenêtre source ou l’origine BAKE et le fichier
d’entrée (chemin, identité sur disque, taille et date de modification).
Un BAKE absent n’est pas remplacé silencieusement par la source brute.

Le premier clic envoie `separate_clip_stems(clipId, stem)` une seule fois.
Après contrôle de l’identité et de la longueur des deux WAV, une transaction
SQLite associe les deux chemins, leurs formes d’onde, le décalage et la voix
choisie. Les fichiers ne sont conservés et la progression ne passe à 100 %
qu’après validation. En cas d’erreur avant validation, les gardes tentent de
retirer uniquement les nouveaux fichiers du rendu. Un arrêt brutal peut
laisser des WAV non référencés, mais ne réécrit pas ceux de l’ancien mix.
Les bascules sans calcul gardent `set_timeline_clip_stem`.
Pas de migration de la bibliothèque ni de changement du format de projet.

## Médias des projets et nettoyage des brouillons — 2026-12-20

Le nom du fichier n’est plus le nom du dossier de médias. Sous `MixCanvas Files`,
une session de travail démarre dans `.draft-<UUID>` (créé au premier rendu).
La première sauvegarde attribue un dossier `Project-<UUID>` indépendant du
titre. Le champ JSON facultatif `mediaId` conserve cette identité à la
réouverture ; il accepte un UUID, pas un chemin de dossier. Enregistrer de
nouveau au même chemin conserve l’identité. « Enregistrer sous » vers un
autre chemin en attribue une nouvelle, même si le nom est identique.
Le format du projet reste 2 ou 3 selon les options de tempo, sans migration SQLite.

Pour les sauvegardes sans `mediaId`, les chemins existants restent la référence :
pas de déplacement ni de suppression lors du chargement. Les nouveaux rendus
ont leur propre dossier, dont l’identifiant sera inscrit à la sauvegarde.
Un vieux projet peut donc toujours avoir besoin de `Scratch/stems`,
`Scratch/bakes` ou d’un dossier nommé d’après son ancien titre. Conserver tout
`MixCanvas Files`, y compris les dossiers cachés, en plus des projets et sources.

À la fermeture, `media::sweep_orphans` ne visite que le brouillon actif de
cette exécution, jamais un projet ouvert ou sauvegardé, un ancien brouillon
ou `Scratch`. Il écarte les répertoires liés ou redirigés et ne cible que les
fichiers réguliers `clip-*.wav` dans `stems` et `bakes`. La bibliothèque et
les références des clips sont vérifiées avant toute suppression. En cas de
doute, les fichiers restent en place. Le cache de normalisation reste géré
séparément par le bounce. Une fermeture interrompue ou un changement de projet
peut donc laisser des médias non utilisés sur disque.

## Bounce WAV/MP3 : protection des sources — 2026-12-20

La commande `bounce_mix` prépare le plan et la liste des chemins protégés sous
le même verrou SQLite, puis le libère avant les accès aux fichiers. Cette liste
couvre la bibliothèque, les stems et les BAKE actifs ou conservés pour Undo.
Dans `audio/bounce_output.rs`, le contrôle des noms couvre aussi une source
momentanément absente. Si la destination existe, `same-file` compare les
identités sur disque (liens physiques inclus), sans garder toute la bibliothèque
ouverte. Un lien symbolique en destination est refusé. Le contrôle du dossier
parent résolu réserve Scratch et les dossiers stems/bakes des projets, y
compris ceux qui ne sont plus ouverts. Le BAKE interne peut écrire dans son
dossier mais suit le même contrôle des entrées audio et la même publication.

Le rendu écrit dans un voisin exclusif `.bounce-tmp`. Les deux formats
terminent l’encodage, le WAV finalise son en-tête, les tampons sont vidés
puis le fichier est synchronisé et fermé. L’identité de la destination est
revérifiée avant le renommage, sans effacement préalable de l’ancien export.
Le 100 % suit le renommage. Prévoir l’espace du nouvel export à côté de
l’ancien et, si la normalisation est activée, celui du cache PCM séparé.
Les temporaires sont nettoyés à la sortie normale ou sur erreur gérée.

Le moteur de lecture conserve son repli silencieux en direct. Le bounce vérifie
les erreurs d’ouverture différée, de positionnement requis et de trame
incomplète après la lecture, dès la première passe en mode normalisé.
Une fin de flux ordinaire, y compris lors de l’interpolation, reste normale ;
les erreurs que Rodio masque comme une fin de flux ne sont pas distinguables.
La vérification finale détecte un remplacement du fichier, pas une modification
en place du même fichier. Ce mécanisme ne verrouille pas les autres applications.

## Recherche dans la timeline — 1.9.5 (2026-11-17)

Une loupe discrète complète la colonne Undo/Redo et reste disponible à la largeur
minimale de la fenêtre. Elle ouvre un panneau temporaire, ancré au bouton, avec
focus dans la saisie. La recherche réutilise la normalisation de la bibliothèque
(artiste, titre, fichier et chemin; accents, casse et séparateurs ignorés) et
parcourt les clips de toute la session, y compris ceux virtualisés hors écran.
Chaque occurrence conserve son rang dans le mix et affiche sa voie et sa mesure.

Choisir un résultat ne produit aucune commande audio ni écriture dans le projet.
La vue manuelle existante cadre le clip, sa voie devient la cible des raccourcis,
et le défilement vertical le rend visible. Un contour temporaire le repère; une
interaction dans les pistes ou une édition le retire. La vue reste sur le résultat
jusqu'à une nouvelle navigation ou au retour du suivi du transport. Les flèches et
Entrée choisissent un résultat; Échap, la fermeture, un clic extérieur ou le départ
du focus vers un autre contrôle ferment le panneau. Aucun filtre n'est persisté.


## Vitesse libre par morceau — 1.9.5 (2026-11-17)

La bibliothèque porte `tempo_matching_enabled`, activé par défaut. Le clic droit
sur le BPM et la bascule du Beatgrid Editor modifient le même réglage, pour tous
les clips du morceau. Le BPM analysé et les corrections restent intacts. La
bascule prend effet immédiatement et ne dépend pas du bouton Save de la grille.

Un morceau libre ne fournit aucun point à la courbe de tempo. Son lecteur utilise
les secondes écoulées depuis le début du clip, avec rééchantillonnage si nécessaire,
et contourne les grains WSOLA. Les morceaux synchronisés continuent de suivre la
carte globale. Le plan audio inclut le mode dans sa signature de cache.

Les rognages et débordements de boucle gardent leurs unités de beats source.
Leur projection sur la timeline passe par la carte de tempo : ancre musicale vers
secondes, durée native, puis retour aux beats du projet. Le transport, les bornes
visuelles et le bounce utilisent cette même projection. Le dessin de la waveform
suit le temps source même sous une rampe de tempo; déplacer, rogner, boucler,
dupliquer ou insérer un clip libre conserve sa vitesse et ses unités source.
L'insertion recalcule sa réservation de mesures avec les futurs points de tempo.

Les automations de voie restent placées dans la timeline. Pour cuire un clip libre,
les nœuds sont projetés vers une horloge native; l'automation retirée reste stockée
aux coordonnées du projet pour pouvoir décuire. L'historique restaure le mode et
rafraîchit aussi la bibliothèque. Une modification de tempo ou de grille qui
provoquerait un chevauchement sur la même voie ou dépasserait la timeline est
refusée dans la transaction, sans enregistrement partiel.

La base passe au schéma 41, sans changer les morceaux existants : leur mode reste
synchronisé. Les projets contenant un morceau libre utilisent le format 3; les
projets entièrement synchronisés continuent d'utiliser le format 2. Les formats
antérieurs restent lisibles et activent le matching par défaut. La base migrée nécessite MixCanvas 1.9.5 ou une version ultérieure; une copie de
`MixCanvas Files` est nécessaire pour pouvoir revenir à l'ancienne version.


## Insertion avec décalage — 1.9.5 (2026-11-17)

Le nom du morceau et le bouton « + » de la bibliothèque partagent le même
chemin de glisser-déposer. Un clic sur le nom conserve la préécoute; un glissé
supprime le clic de fin de geste. Un dépôt sur l'empreinte d'un clip existant,
ou dont le placement recalé chevaucherait un clip de la même voie, ouvre une
boîte native `<dialog>` : insérer avant, insérer après, ou annuler. Aucun ajout
ni déplacement n'est enregistré avant le choix. Le dialogue gère le focus,
l'arrière-plan inactif et Échap; il annonce le décalage de chaque choix.

La commande d'ajout accepte une cible et une position `before`/`after`
facultatives, validées par désérialisation. Rust recalcule la place depuis la
source et la cible actuelles, en utilisant le début ou la fin visible du clip,
rognage et boucles compris. Il réserve le pré-roll et la durée complète, puis
arrondit le décalage à la mesure supérieure. Les clips commençant au point
d'insertion ou après avancent ensemble sur les quatre voies, avec leurs ancres
de tempo. Les clips commencés avant restent en place; le choix « après » garde
donc la cible à sa position.

Une transaction SQLite déplace aussi les sept tables d'automation et les bornes
des Draw. Les nœuds avancent du dernier au premier pour respecter l'unicité des
positions sans arrondir les échantillons denses. Des points aux deux bornes
de l'insertion empêchent une rampe de s'étirer sur tout le morceau neuf; celui-ci
reçoit un volume de repos, un panoramique centré et des effets à zéro, avec de
brèves rampes aux bords. Une automation traversant le point d'insertion est
séparée à cet endroit.

L'automation retirée des clips cuits suit leurs nouvelles positions. La
restauration de l'historique traduit également ces coordonnées : décuire après
une insertion, une annulation ou un rétablissement rend les nœuds au bon endroit.
L'ajout et tous les décalages forment une seule entrée dans l'historique existant.
Un échec de validation ou d'écriture annule la transaction entière. Le format des
projets et le schéma de la base restent identiques.

## Bounce normalisé — 1.8.1-beta4 (2026-09-27)

La version stable 1.8.2 (2026-10-17) reprend cette chaîne sans changement de
mécanique. Le numéro de version et l'exécutable portable ont été actualisés;
aucune migration de base locale ni du format de projet n'est ajoutée.

Le bounce mastérisé retire le limiteur de protection du transport **et sa borne
fixe à ±0,98**. Le moteur fournit alors au traitement hors ligne toutes les
crêtes float32, y compris celles au-dessus de 0 dBFS; la lecture normale garde
sa protection. Sans cette distinction, mesurer ou limiter le bounce après la
borne mesurerait un signal déjà écrêté.

Quand l'option de normalisation est active, une première passe rend exactement
le programme entendu (tempo, automation, effets et queues) dans un PCM float32
temporaire sous `MixCanvas Files/Scratch/bounce-temp`. Elle relève la plus forte
valeur absolue des deux canaux. Une deuxième passe relit ce même PCM, applique
un **gain constant et lié en stéréo** vers une crête échantillon de 0 dBFS,
borné à +12 dB, puis passe au limiteur de mastering. Le limiteur garde son
plafond propre au WAV ou au MP3. Le PCM est effacé sur succès comme sur erreur.
Le bounce sans normalisation évite cette passe et ce disque supplémentaire.

Le résultat affiche le gain de normalisation et la réduction de gain maximale
du limiteur. Une crête de zéro laisse le gain à l'unité. Ce traitement n'est
pas une mesure de sonie LUFS et ne change pas les balances voulues entre les
morceaux du set. La préférence de la case vit dans la base locale, non dans le
fichier projet, car elle règle une opération d'export et non le mix lui-même.


## Rôle de ce document

Ce document vivant décrit la mécanique sous le capot de MixCanvas : les responsabilités des différentes parties du logiciel, la circulation des données et les règles techniques qui garantissent la synchronisation audio.

Il ne sert pas à décrire l'apparence de l'interface ni à imposer prématurément un langage ou un framework. Toute décision qui modifie le fonctionnement interne doit être reflétée ici. Chaque modification matérielle du projet doit également être inscrite dans le journal de développement le jour où elle est faite. Jusqu'à la 1.0 ce journal est `prereleasechangelog.md`, qui reste sur la machine de l'auteur : il consigne des décisions au jour le jour, utiles pour reprendre le contexte et sans intérêt pour qui clone le programme.

Dernière mise à jour : 2026-12-18

## Vision du produit

MixCanvas est un éditeur de mix DJ volontairement simple. Il doit permettre de construire un mix sur une timeline musicale sans accumuler les fonctions d'une station audio complète.

Le projet est destiné à devenir un logiciel maison distribué gratuitement avec son code source dans un dépôt GitHub public. Le dépôt devra porter une licence open source explicite; le simple fait de rendre le code visible publiquement ne définit pas les droits de réutilisation et de distribution.

La version 0.1 vise les fonctions suivantes :

- bibliothèque locale de fichiers MP3, WAV et FLAC;
- analyse automatique du BPM, des beats et du premier temps;
- correction manuelle minimale de l'analyse;
- bouton Preview pour chaque morceau;
- timeline de trois pistes stéréo;
- déplacement de clips avec snapping musical;
- courbe globale de tempo avec segments constants ou progressifs;
- outil manuel Tap 1 sur plusieurs mesures;
- time-stretch conservant la tonalité;
- transport Play/Pause;
- traitement audio interne en virgule flottante 32 bits;
- sauvegarde et réouverture d'un projet.

## Principes fondamentaux

### Édition non destructive

MixCanvas ne modifie jamais les fichiers audio originaux. Un projet conserve des références vers les fichiers ainsi que des instructions de lecture : piste, position, point d'entrée, durée et paramètres de synchronisation.

### Temps musical et temps audio

L'interface manipule principalement des mesures et des beats. Le moteur audio convertit ensuite ces positions musicales en temps réel et en positions d'échantillons.

Cette séparation est essentielle : une position exprimée seulement en secondes ne resterait pas musicalement stable après une modification de la courbe de tempo.

### Tempo global du projet

Le projet possède une seule courbe de tempo globale. Toutes les pistes audibles suivent cette courbe simultanément. Les clips ne possèdent pas de courbes de tempo indépendantes, car elles pourraient les désynchroniser lorsqu'ils jouent ensemble.

### Time-stretch sans changement de tonalité

Chaque clip est adapté au tempo du projet par time-stretch. Sa hauteur musicale doit demeurer stable. Le comportement de type varispeed, où le tempo et la tonalité changent ensemble, ne fait pas partie du fonctionnement normal de MixCanvas.

À un instant donné, le facteur de lecture dépend du BPM cible du projet et du BPM source du morceau. Ce facteur peut évoluer continuellement pendant une rampe de tempo.

### Traitement interne float32

Le décodage, le time-stretch, le mixage et les gains utilisent des échantillons en virgule flottante 32 bits. Cette représentation procure du headroom pendant les calculs internes. Le bus master doit malgré tout posséder un contrôle de gain, un indicateur de niveau et une protection explicite contre l'écrêtage à la sortie.

### Effets internes modulaires

L'évolution prévue du produit comprend des effets maison simples, notamment un compresseur, un limiteur et un compresseur avec entrée sidechain. Ils seront conçus comme des modules DSP internes plutôt que comme des plugins VST chargés dynamiquement.

Le premier de ces modules est en place : un limiteur master occupe la fin du bus, à l'endroit où la sortie était auparavant simplement écrêtée. Sa réduction de gain est stéréo-liée, dérivée du pic de la trame plutôt que de chaque canal séparément, afin qu'une limitation ne puisse jamais déplacer l'image stéréo. La borne physique subsiste après le limiteur, en dernier recours pour le bref dépassement qu'une attaque finie ne rattrape pas. Son activation suit le même mécanisme que Mute et Solo — un atomique partagé avec la source déjà en file — donc elle est audible immédiatement sans reconstruire le plan.

### Mesure du master — 2026-12-21

En lecture, `TimelineMixSource::finish_master_frame` distingue trois informations :

- **L/R** : les deux enveloppes suivent les échantillons de sortie après le gain stéréo de `LIMIT` et la borne de sécurité ±0,98. Une seule lecture de la génération de réinitialisation suffit par trame stéréo.
- **GR** (ambre) : le gain déjà calculé par le limiteur est inférieur à 0,999 (environ 0,009 dB de réduction). Ce seuil écarte le résidu d’arrondi en fin de relâchement. Le témoin reste visible 200 ms après le retour au-dessus du seuil et s’éteint dès le contournement de `LIMIT`.
- **OL** (rouge) : le signal après limitation, juste avant la borne, dépasse 0,981 en valeur absolue (marge de 0,001 contre les arrondis), ou un échantillon non fini a dû être neutralisé. Maintien : 750 ms. Une attaque de 2 ms laisse parfois passer une crête : GR et OL peuvent alors s’allumer ensemble.

Les deux voyants partagent l’octet atomique existant (bit 0 : OL, bit 1 : GR). Le transport transmet `meterReduction` avec `meterOverload` et les niveaux, sans appel supplémentaire. En pause, les valeurs publiées restent nulles. `StereoVuMeter` actualise son affichage uniquement lorsqu’un segment ou un voyant change. Aucun nouveau traitement du signal ni changement du mastering de bounce.

Le second module est un compresseur de collage placé avant le limiteur, avec un caractère fixe plutôt que des réglages exposés : un seul bouton doit donner un résultat utilisable. Seuil à −12 dBFS, rapport 2:1, genou doux de 6 dB, attaque de 10 ms, retombée de 120 ms et makeup de +2 dB. Les pistes reposant à −4 dB, une passe dense somme quelques décibels sous la pleine échelle : le compresseur travaille donc sur la moitié forte du matériel et laisse les passages calmes tranquilles. L'attaque n'est délibérément pas plus rapide, afin que le transitoire du kick passe intact.

Son détecteur écoute le mix à travers un passe-haut à 120 Hz. C'est le choix qui compte le plus pour ce répertoire : alimenté par le signal complet, le kick s'approprie toute la réduction de gain et fait plonger le morceau à chaque temps. En écoutant au-delà du grave, le compresseur répond à l'ensemble du mix et le kick conserve son poids; la compression devient dépendante de la fréquence plutôt que pilotée par les basses.

Le même bouton engage une teinte de console en deux temps. D'abord un relief : plateau grave de +2 dB sous 90 Hz, puis **une cloche** de +1 dB centrée à 13 kHz, de facteur de qualité 1,2. Ensuite une saturation, car un relief ne fait que déplacer l'équilibre d'un signal — ce qui le colore vraiment, ce sont des harmoniques.

Le haut fut d'abord un plateau de +2 dB au-dessus de 10 kHz, et ce choix était mauvais pour une raison de forme : un plateau monte à sa pleine valeur et **y reste jusqu'à Nyquist**. Il levait donc 18 kHz aussi fort que la bande d'air — une étendue que rien ne reproduit et que personne n'entend, qui coûte de la marge et, sur le chemin MP3, coûte des bits. Une cloche fait le même travail là où il s'entend et revient à zéro au-dessus : +1,0 dB à 13 kHz, +0,13 à 18 kHz, +0,03 à 20 kHz.

Le grave, lui, a fait un aller-retour qui vaut d'être retenu comme leçon de méthode. En adoucissant le « smiling V » on l'a descendu de 2,0 à 1,5 dB **par symétrie**, alors que seul le haut posait problème. À l'écoute la coupe s'est révélée trop franche, et il est revenu à +2,0. Mesuré pondéré en bruit rose, l'étage de couleur retrouve alors exactement le +1,57 dB qu'il avait avant : le grave porte l'essentiel de cette énergie, si bien que le rendre suffit à ramener le niveau sans rien redonner à la partie du spectre qu'on voulait calmer. Corollaire : le seuil du limiteur de mastering, descendu à −4,0 dB pour compenser la perte, est revenu à −3,7 puisque la perte n'existe plus — un défaut doit rester rattachable à quelque chose, et celui-là ne l'était plus qu'à un défaut réparé.

Ce bouton est **allumé d'entrée** dans une bibliothèque neuve. Un bus de console a sa colle et sa couleur en permanence; les découvrir par un interrupteur éteint veut dire mixer un moment sans, puis tout rééquilibrer en les allumant. Une bibliothèque existante garde ce sur quoi elle a été laissée, et un projet enregistré porte son propre état : un changement de défaut ne doit pas réécrire le son de ce qui est déjà fait.

La saturation est un écrêteur cubique doux, la courbe la plus économique ayant une forme musicale : rigoureusement linéaire à l'origine, elle se cintre progressivement et s'aplatit à ±2/3. Étant cubique, elle ne produit d'une sinusoïde que le fondamental et une harmonique trois — le contenu harmonique est borné par construction, et c'est ce qui rend le suréchantillonnage inutile ici.

Elle ne s'applique qu'au corps du mixage, sous 5 kHz. Deux raisons, qui pointent dans le même sens. L'harmonique trois de tout ce qui vit dans cette bande retombe sous 15 kHz et reste donc à l'intérieur du spectre : rien ne se replie. Et c'est de toute façon là que la chaleur a sa place; la même courbe appliquée aux cymbales n'ajouterait que de la friture. Le haut du spectre est séparé par un passe-bas puis rendu intact.

L'ordre compte : les plateaux passent en premier, pour que le relief sous le kick attaque le saturateur plus fort que le reste — c'est de là que vient le poids d'une grande console. Saturer d'abord et égaliser ensuite ne ferait qu'égaliser une distorsion déjà commise.

La profondeur est réglée par un mélange à 30 % et non par un gain d'entrée : la plage utile du cubique est exactement ±1, qui est aussi la plage d'un échantillon, donc pousser davantage ne ferait qu'enfouir les crêtes dans la partie plate de la courbe, là où elle cesse d'être musicale pour devenir un écrêteur. Mesuré sur un 200 Hz à 0,8 : le fondamental perd 0,36 dB et l'harmonique trois arrive à −35 dB. De la matière, pas de la distorsion.

L'ensemble tourne en permanence afin que l'état des filtres reste chaud; un fondu de 8 ms commute la teinte sans clic.

Le rapport 2:1 est calculé sans logarithme sur le thread temps réel : à ce rapport, la sortie compressée vaut `sqrt(seuil × pic)`, donc le gain se réduit à une seule racine carrée, à laquelle le genou est mêlé par un `smoothstep`.

Le troisième module est la compression à entrée sidechain. Elle n'a pas d'interrupteur global : un clip porte la clé ou ne la porte pas, et cette désignation est déjà la commande — un second contrôle par-dessus n'aurait fait que dupliquer le premier. Un clip de la timeline peut être désigné comme clé; il se tait quand il recouvre un receveur Duck actif et n’impose son pompage qu’aux receveurs. Ailleurs, il joue normalement. Cette dernière propriété est ce qui permet d'employer un morceau entier comme clé plutôt qu'une boucle de kick muette.

Le détecteur écoute l'audio réel de la clé à travers un passe-bas à 150 Hz, et non la grille de temps : le pompage suit donc le rythme effectivement joué, y compris syncopé, et reste juste même si le BPM est mal estimé. Écouter au-delà du grave serait ici la même erreur que pour la détection du downbeat — les charleys d'un morceau complet déclencheraient le duck.

Mais un passe-bas ne suffit pas, et l'erreur mérite d'être consignée : une ligne de basse occupe exactement la bande du kick et s'y maintient. Un détecteur de **niveau** la lit donc comme un seul coup interminable et réduit le gain en continu — ce qui s'entend comme un compresseur qui se comporte mal, pas comme un pompage par kick. Ce qui distingue les deux est le **transitoire**, non le niveau.

Le déclenchement compare donc deux enveloppes d'énergie de la bande grave : une rapide de 15 ms, qui suit l'attaque d'un coup, et une lente de 300 ms, qui suit le niveau que le grave tient depuis un moment. Un kick fait décoller la première au-dessus de la seconde; une note de basse tenue les fait monter ensemble et ne déclenche rien. Les deux mesurent l'énergie et non l'amplitude, ce qui importe : comparer une enveloppe de crête à une enveloppe de moyenne donne, pour une sinusoïde stable, un rapport voisin de 1,57 quel que soit le niveau — assez près de tout seuil raisonnable pour se déclencher. Deux énergies lissées convergent en revanche vers la même valeur sur un signal stable, si bien que leur rapport se pose à 1 et que seule une hausse réelle peut le soulever.

Le seuil est de deux fois et demie l'énergie, environ 4 dB. Un kick plus faible que la basse qui l'accompagne ne le franchira pas; un tel kick fait de toute façon une mauvaise source de déclenchement, et abaisser encore la barre laisserait passer de simples notes de basse.

Le tempo intervient deux fois : il minute la retombée, et il fixe une fenêtre réfractaire d'un demi-temps pendant laquelle rien ne peut redéclencher. Un kick ne peut pas être suivi d'un autre plus tôt, et cette fenêtre empêche la queue d'un kick, ou une note de basse tombant juste après, de déclencher une seconde fois. Le détecteur ne se cale volontairement pas sur les *positions* de la grille : l'effet dépendrait alors de l'exactitude de la beatgrid, et une grille fausse ferait taire de vrais kicks.

La retombée est la forme même de l'effet. Elle est linéaire en décibels, obtenue en multipliant le gain par un facteur constant à chaque trame : c'est le gonflement droit que l'oreille lit comme du pompage, là où une retombée à un pôle remonterait l'essentiel du chemin d'un coup puis traînerait. Sa durée vaut neuf dixièmes d'un temps du projet, de sorte que le gain revienne à l'unité juste avant le kick suivant; ce quasi-rendez-vous est ce que l'on entend respirer. La profondeur nominale de 15 dB est modulée par le volume et le panoramique de la clé.

Une seule clé peut exister à la fois : en désigner une libère la précédente dans la même transaction, sans quoi le projet serait brièvement creusé deux fois. Contrairement aux interrupteurs master, changer de clé modifie ce qui est audible et reconstruit donc le plan de lecture au lieu de basculer un atomique.

L'ordre de la chaîne master est **duck, puis compresseur, puis limiteur** — l'ordre d'une console, le sidechain appartenant au mixage et les processeurs master à ce qui en sort. La conséquence mérite d'être connue en mixant : un compresseur relève ce que le duck vient de creuser, donc activer `COMP` adoucit le pompage.

La version 0.1 n'a pas à exposer ces effets, mais le moteur ne doit pas empêcher leur ajout. Le chemin audio doit donc pouvoir accueillir ultérieurement une chaîne d'effets par piste et une chaîne d'effets sur le bus master.

Un module DSP interne devra :

- recevoir et produire des blocs audio stéréo float32;
- exposer des paramètres identifiés et sauvegardables;
- offrir un état Bypass;
- déclarer sa latence lorsque celle-ci n'est pas nulle;
- traiter l'audio sans allocation, verrou, accès disque ni attente dans le chemin temps réel;
- pouvoir recevoir une entrée d'analyse distincte pour un éventuel sidechain.

MixCanvas n'hébergera pas de plugins externes. Aucun support VST3, Audio Unit ou autre format de plugin tiers n'est prévu. Le mot « plugin » désigne uniquement, lorsque nécessaire dans les discussions, un effet maison compilé directement avec le logiciel. Le terme privilégié dans l'architecture est « module DSP interne ».

### Licence et dépendances

Les dépendances doivent être sélectionnées en fonction d'une distribution gratuite et open source. Leur licence, leurs avis de droits d'auteur et les obligations liées aux binaires distribués doivent être consignés avant leur intégration.

MixCanvas est distribué sous la GNU Affero General Public License version 3 uniquement, identifiée par l'expression SPDX `AGPL-3.0-only`. Le texte intégral officiel est conservé dans le fichier `LICENSE`.

Ce choix est compatible avec l'utilisation envisagée de Rubber Band sous GPL version 2 ou ultérieure et d'Essentia sous AGPLv3. Le jalon 0.0.3 utilise toutefois un analyseur BPM maison écrit en Rust et n'intègre pas Essentia. L'architecture doit malgré tout garder le moteur d'analyse interchangeable et isoler le moteur de time-stretch derrière une interface interne afin de limiter le couplage technique aux dépendances.

### Stack logicielle adoptée

La première plateforme de développement est Windows. Les choix doivent demeurer portables afin de permettre une prise en charge ultérieure de macOS, mais la version 0.1 sera validée d'abord sur Windows.

La stack initiale est la suivante :

- Tauri 2 pour l'application desktop et l'intégration avec la WebView système;
- React et TypeScript pour l'interface;
- Rust pour le moteur audio, l'accès aux fichiers et l'état applicatif faisant autorité;
- Rodio comme couche de Preview initiale au-dessus de CPAL et Symphonia;
- CPAL pour la sortie audio native;
- Symphonia via Rodio pour le décodage MP3, WAV et FLAC vers des échantillons float32;
- SQLite embarqué par rusqlite pour la bibliothèque persistante, sans serveur ni DLL SQLite système.

L'interface TypeScript n'est jamais l'autorité temporelle audio. Elle transmet seulement des commandes de haut niveau au moteur Rust et reçoit des états destinés à l'affichage. Aucun bloc PCM ne doit traverser l'IPC de Tauri.

Rodio permet de valider rapidement la Preview et le périphérique audio. Son utilisation dans le jalon 0.0.1 ne signifie pas que le futur moteur de timeline reposera sur son modèle de lecture. La timeline, le time-stretch variable et le mixage à trois pistes devront rester derrière nos propres abstractions audio.

### Isolation et reproductibilité des dépendances

Les outils de compilation — Node.js, pnpm, Rustup, Microsoft C++ Build Tools et WebView2 — sont des prérequis système de développement. Ils ne seront pas requis sur la machine d'un utilisateur qui installe une version compilée.

Les dépendances du projet et leurs artefacts restent sous la racine du dépôt :

- `.corepack` pour la version de pnpm verrouillée par le projet;
- `.pnpm-store` et `node_modules` pour JavaScript;
- `.cargo-home` pour le registre et le cache des crates Rust utilisés par les scripts du projet;
- `src-tauri/target` pour les artefacts Rust;
- `dist` pour le frontend compilé.

Ces dossiers sont exclus de Git. `pnpm-lock.yaml`, `Cargo.lock` et `rust-toolchain.toml` fixent les versions nécessaires pour reconstruire le projet sur une autre machine. Le store virtuel global de pnpm est explicitement désactivé. Les scripts racine utilisent le Corepack système avec `COREPACK_HOME` redirigé dans le dépôt : une installation globale de pnpm et une modification du `PATH` ne sont donc pas nécessaires. `scripts/dev.ps1` fixe aussi `CARGO_BUILD_JOBS=1` afin de limiter la mémoire utilisée par une reconstruction Tauri sur une machine de développement déjà chargée. Les lanceurs `.cmd` démarrent les scripts PowerShell avec une exception d'exécution limitée au processus courant, sans modifier la politique de sécurité globale de Windows.

Le transport musical donne la position du playhead. Play, Pause et Seek agissent d'abord sur sa position en beats. En suivi détaillé, le projet défile autour du trait central. Dès que le projet entier tient dans la fenêtre, le contenu reste centré entre deux marges égales et le trait parcourt le mix selon la position réelle de lecture.

Un clic de seek est converti depuis le rectangle de la règle ou de la voie réellement cliquée. Ce rectangle intègre déjà la marge de centrage ou la translation et la marge virtuelle : `x local / pixelsParBeat` est donc directement le beat demandé. Soustraire la marge une seconde fois ramènerait les clics vers le début du projet.

La borne de zoom extérieure s'arrête volontairement un cran avant l'ajustement parfait : le projet occupe une fraction de la largeur, si bien qu'atteindre la limite se lit comme une limite plutôt que comme une commande bloquée, et que les deux extrémités du mix sont visibles d'un coup d'œil. Cela garantit un playhead continu, stable et aligné avec l'axe musical de la timeline.

Le zoom de la timeline est ancré au playhead. Les événements de molette sont regroupés en une seule variation bornée par image affichée, ce qui évite les valeurs d'échelle transitoires lors d'une rafale de micro-événements. L'échelle (`pixelsPerBeat`) et l'ancre de virtualisation (`renderedBeat`) sont capturées depuis le même beat affiché et validées ensemble, dans une transaction React synchrone déclenchée par le `requestAnimationFrame` du zoom. Une session chargée peut donc conserver l'ancienne image correcte un peu plus longtemps, mais ne peut plus présenter une image hybride faite de la nouvelle échelle et de l'ancienne fenêtre virtualisée.

La géométrie consultée par le transport impératif obéit à une règle stricte : elle décrit toujours le **dernier DOM effectivement validé**. Elle n'est jamais modifiée pendant la fonction de rendu React, car un tick du transport peut survenir pendant ce rendu et déplacer `scrollLeft` avant que clips, grille et waveforms aient reçu la géométrie correspondante. Le nouveau snapshot géométrique n'est publié que dans le `useLayoutEffect` suivant le commit; ce même effet replace ensuite la vue. Ce séquençage ferme la trame de désynchronisation qui devenait visible pendant un zoom sur les sessions lourdes.

L'atomicité du DOM a nettement réduit le défaut, sans éliminer un dernier flash inférieur à une image. Trois essais directs ont ensuite été écartés parce qu'ils ne changeaient absolument pas le résultat sur la session lourde de référence : `--disable-threaded-scrolling`, `--disable-partial-raster`, puis un double tampon du seul viewport par la View Transition API. Aucun de ces mécanismes ne doit rester dans le chemin de production lorsqu'il n'apporte aucun bénéfice. Le diagnostic suivant porte donc sur le volume de travail de la session elle-même, plutôt que de répéter une analyse vidéo qui n'avait pas reproduit fidèlement la perception à l'écran; cette frontière évite de confondre coût de calcul, rasterisation et déplacement géométrique.

La session portable lourde du 15 août a finalement fourni une mesure locale plus utile qu'une nouvelle vidéo : **20 clips, 4 198 échantillons de filtre, 286 points de panoramique et 327 441 buckets de waveform référencés**. Le zoom retriait les 4 198 points à chaque cran alors que leur ordre musical ne changeait pas. Ils sont maintenant triés uniquement lorsque les données ou un brouillon changent, puis la fenêtre visible conserve leurs échantillons exacts. Un essai de réduction à un extrême par pixel a été retiré : même si les points supprimés partageaient une colonne d'écran, ils participaient aux rampes caractéristiques dessinées pendant le drag et la forme « triangle rectangle » n'était plus fidèle.

Le test par touche `R` ou `T` maintenue rend le défaut reproductible en continu : chaque répétition déclenche un nouveau commit global de géométrie. Il a permis d'écarter une hypothèse supplémentaire. Remplacer le SVG de filtre par un `canvas` borné à la fenêtre n'a produit aucune amélioration du flash et a altéré la forme visuelle des filtres; cet essai a donc été intégralement retiré après RC5. Le rendu SVG exact de RC4 demeure l'autorité. Cette invalidation indique que le coût propre des filtres n'est pas le déclencheur du défaut résiduel; la prochaine correction doit viser la publication de la géométrie globale, sans changer les primitives de dessin.

RC6 a ajouté temporairement un test A/B interne au même chemin de zoom. `R/T` conservait le recentrage natif; `Shift+R/T` validait exactement la même géométrie React sans écrire `scrollLeft`. Les deux cas ont produit le même défaut sur la session lourde : le défilement natif est donc mis hors de cause, et la sonde a été retirée immédiatement.

RC7 a ensuite essayé un handoff **FLIP** par `scaleX`. Le résultat a empiré le défaut : dans le compositeur logiciel de WebView2, transformer la surface a ajouté une nouvelle texture à synchroniser au lieu de masquer les anciennes. L'essai a donc été intégralement retiré; aucune transformation ne participe au zoom.

Le commit exact était toutefois encore lancé **dans** `requestAnimationFrame`. Un callback rAF s'exécute juste avant la phase de style, layout et peinture que Chromium prépare pour l'image courante. Placer plusieurs milliers de changements de coordonnées à cet endroit retire précisément au navigateur le temps dont une session lourde a besoin et favorise une présentation avec des tuiles périmées. La file de zoom conserve le rAF pour regrouper les entrées, mais celui-ci poste maintenant un timer à zéro. Cette tâche s'exécute après que l'image complète précédente a eu l'occasion d'être présentée et laisse presque un cycle d'affichage au commit atomique avant la suivante. Le DOM, les SVG et `scrollLeft` restent identiques au chemin RC4; seul le calendrier de publication change.

`ClipWaveform` séparait déjà les données en pyramide et en fenêtre visible, mais le navigateur devait encore mettre à l'échelle et retesseller quatre chemins SVG par clip pendant le zoom. Chaque tranche visible est maintenant rasterisée dans son propre `canvas` à partir des mêmes buckets min/max et RMS. Le bitmap n'est repeint que lorsque les indices de buckets source ou le niveau de pyramide changent; un cran de zoom ordinaire ne modifie que sa position et sa largeur CSS. Cette stratégie correspond au cache de waveform d'un DAW : le calcul d'analyse reste réutilisable et les extrêmes sont préservés, tandis que WebView2 n'a plus de géométrie vectorielle longue à reconstruire à chaque image. Le cache demeure borné à la fenêtre visible de chaque clip et une vraie nouvelle tranche l'invalide immédiatement.

Le suivi de lecture passe par le **défilement natif écrit sans lecture**. La surface musicale reçoit une demi-largeur de viewport vide avant et après le projet; écrire `scrollLeft = beat × pixelsPerBeat` garde donc ce beat sous la ligne centrale. Le playhead n'appartient plus à cette surface : c'est une superposition fixe au-dessus du viewport. La trace du 2 août a montré que translater le conteneur complet en rendu logiciel repeignait `timeline-content` sur une zone non bornée, jusqu'à 15,7 ms pour une seule opération. Le défilement conserve le centrage sans déplacer ce sous-arbre de clips, courbes et waveforms à chaque tick.

Le viewport `.timeline-scroll` est une frontière explicite de layout et de peinture (`contain: layout paint`). Il a déjà une hauteur définie et un débordement masqué; cette isolation ne change donc ni sa géométrie ni ce qui est visible, mais interdit à une invalidation de scroll de remonter inutilement jusqu'au document complet en rendu logiciel. Une tentative supplémentaire avec `will-change: scroll-position` n'a pas réduit la rasterisation dans les traces comparables et n'est pas conservée : Chrome possédait déjà sa couche de scroll dédiée.

La trace de validation sur 23,896 s confirme l'effet attendu : `Layerize` passe de 194,8 à **11,6 ms/s**, `Paint` de 178,0 à **93,7 ms/s** et `Layout` de 23,4 à **15,5 ms/s**. Les trois rangées musicales sont encore peintes vingt fois par seconde — le mode logiciel doit copier les pixels exposés par le défilement — mais une passe coûte au plus 3,19 ms et ne porte plus sur une surface infinie. C'est un coût borné, compatible avec le déplacement continu du timeline.

Le zoom ne possède toujours ni aperçu intermédiaire par `scaleX`, ni conteneur forcé en calque par `will-change` : grille, clips, courbes, waveforms et playhead n'existent qu'à une seule échelle validée par image. Le viewport conserve un `overflow-x: hidden`; son `scrollLeft` est l'unique déplacement vivant de la lecture et il n'est jamais lu dans le cycle de rendu.

Les clips audio sont virtualisés côté interface : seule la fenêtre visible, augmentée d'une marge supérieure au seuil de rafraîchissement de vue, possède des titres, boutons et conteneurs de waveform dans le DOM. La timeline audio et son plan de lecture gardent tous les clips : cette sélection ne touche qu'au rendu React. Les numéros de clips et la recherche des morceaux de bibliothèque sont pré-indexés, afin qu'une session longue ne transforme pas chaque rendu en recherche quadratique.

L'afficheur BPM suit le playhead hors du cycle React. Une rampe de tempo peut changer ses deux décimales à chaque poll audio; le texte du readout est donc écrit directement dans son `span`, comme le playhead et les VU-mètres. Un changement de BPM vivant ne doit jamais reconstruire la timeline, ses clips ni ses waveforms.

Les gestes Draw Pan et Volume sont des groupes persistants. Les points précis restent dans les tables d'automation pour le DSP, mais portent un `draw_group_id`; `timeline_draw_groups` conserve la voie, l'étendue, le type (`step`, `sine`, `triangle`) et la période du geste. La timeline les dessine comme **un seul chemin SVG par Draw**, sans poignée intermédiaire, avec un échantillonnage visuel borné par la largeur réelle du viewport. Les points audio originaux ne sont ni supprimés ni modifiés par cette simplification. Les nodes manuels n'ont pas de groupe et restent éditables. Un clic droit dans la plage d'une courbe Draw propose `Delete Draw` — ou les deux suppressions nommées quand Pan et Volume se recouvrent — et efface atomiquement le groupe concerné sans toucher aux nodes manuels. Les groupes suivent un clip déplacé et font partie des instantanés Undo/Redo ainsi que des fichiers de projet.

Le mode de rendu se choisit **au lancement**, et non plus à la compilation. La variante `disable-gpu` a disparu : `RenderMode` lit `--no-gpu`, `--gpu-safe` ou `--gpu` et ajuste `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` avant la création du premier WebView, en préservant les arguments déjà présents. Le dessin logiciel a été le défaut de juillet 2026 à la 1.6, parce que certains pilotes faisaient déchirer le compositeur matériel de WebView2 pendant un zoom et qu'aucun soin de notre côté n'y changeait rien. Une seule feature de compilation subsiste, `embed-resources`, qui produit le portable d'un seul fichier.

Premier artefact observé en rendu matériel depuis ce basculement : la fenêtre d'égalisation d'un clip clignotait le temps d'une trame, sur une carte NVIDIA d'une génération précédente, et seulement en accélération complète — `--no-gpu` et `--gpu-safe` en étaient tous deux exempts. La cause n'était pas le mode de rendu mais un `backdrop-filter` : c'était le seul de la feuille posé sur du contenu en mouvement, puisque l'éditeur de grille et l'aide se consultent à l'arrêt tandis que l'EQ reste ouvert pendant que la timeline défile. Le compositeur devait relire le fond à chaque image. Le flou est retiré et le voile densifié; le défaut ne remet pas le défaut de rendu en question, mais il rappelle où regarder en premier la prochaine fois — vers ce qu'on demande au compositeur, avant de soupçonner le pilote.

**Le défaut est l'accélération complète depuis la 1.6.** Le compromis a changé de sens, et c'est la correction de la géométrie de zoom qui l'a retourné : une fois les éléments synchronisés à chaque cran, ce qui restait était une image blanche pendant que le processeur repeignait seul une surface longue. Le déchirement qui avait motivé le repli logiciel n'est pas reparu sur la session lourde de référence, alors que le rendu matériel supprime visiblement l'image vide. La mesure prime sur le principe, mais elle a été prise sur une machine : `--no-gpu` reste la porte de sortie, et `--gpu-safe` l'entre-deux, précisément parce que ce type de défaut appartient au pilote plus qu'au programme.

La découpe d'un clip s'arrête au temps entier le plus proche. La tête de lecture est à la milliseconde près et couper là donnait des clips de 4,0173 temps; or une ancre est un entier et `snap_anchor_beat` la pose à la mesure, si bien qu'aucune position de la grille ne pouvait suivre un tel clip bout à bout. Boucler une mesure prise à la main laissait donc un trou de silence, que rien ne permettait de combler — la seule place autorisée mordait sur l'originale de dix-sept millièmes de temps. L'arrondi vit dans `split_timeline_clip` et non dans l'interface : la touche `B` et le menu doivent couper au même endroit, et une règle posée à un seul des deux finit par diverger.

Le format de projet doit porter **tout** ce qu'une session contient, et c'est le contrat le plus facile à rompre du programme. Une propriété nouvelle traverse sept endroits — schéma SQLite, instantané Rust, types TypeScript, format de fichier, restauration d'Undo, duplication, scission — et l'ajouter à cinq d'entre eux suffit à faire passer tous les tests. C'est exactement ce qui est arrivé deux fois : les quatre champs de coupure et de boucle, puis les quatre collections de passes d'effets, ont vécu dans la base et le moteur sans jamais atteindre le fichier. Les tests comptaient les clips et vérifiaient les positions, jamais le reste. Un aller-retour compare désormais **chaque** champ réglé loin de sa valeur d'usine, et un second vérifie qu'un fichier ancien, privé de ces champs, se relit encore.

Le chargement d'un projet **vide les tables d'effets sans condition**, y compris pour un fichier qui n'en porte aucune. Sans cette purge, ouvrir un projet laissait jouer les passes de la session précédente : les collections étaient indépendantes des clips et rien ne les effaçait. Le défaut se cachait derrière l'usage le plus courant — rouvrir aussitôt dans la même base, où les passes en place sont justement les bonnes.

Les tables d’attente historiques du schéma 37 (`removed_clip_stems` et `removed_clip_bakes`) restent compatibles avec les anciennes bases. Elles ne servent plus à rattacher un média par numéro de clip ; voir « Undo / Redo : retrouver le bon rendu ».

UNBAKE détache le WAV sans le supprimer : une sauvegarde antérieure peut encore le désigner. Le nettoyage se limite au brouillon courant selon les règles décrites en tête de ce document.

Une scission et une duplication recopient le chemin d’un stem ou d’une cuisson, pas son contenu. Lors du déplacement initial ou d’une copie, `relocate_project_media` traite chaque fichier une seule fois et réécrit les références actives qui le partagent.

L'écriture d'un projet se fait à côté puis **écrase la destination par renommage**, sans la retirer d'abord. Une première version le faisait, au motif que Windows refuserait un renommage sur un fichier existant : c'est faux, `rename` s'appuie sur `MoveFileEx` avec remplacement. La suppression était donc inutile, et c'est elle qui ouvrait le trou qu'on voulait fermer — passé ce point, la dernière version valide n'existait plus nulle part, et un échec du renommage ne la rendait pas. Le temporaire porte aussi un nom unique créé en exclusivité : le dériver de la destination par `with_extension` faisait qu'enregistrer sous un nom déjà terminé par l'extension de travail visait le même fichier des deux côtés, et l'opération effaçait sa propre source. `fs::write` tronque avant de remplir, et cet intervalle coûtait la dernière version valide en cas de coupure ou de disque plein — celle-là même qu'on remplaçait. Le `sync_all` avant le renommage n'est pas décoratif : sans lui, le nom peut devenir visible avant les octets, et une coupure laisserait un fichier au bon nom et au contenu tronqué, ce qui est pire qu'un ancien perdu puisqu'il a l'air bon. Le temporaire est voisin de la destination, un renommage ne traversant pas les volumes.

La bibliothèque se filtre par une loupe posée au bout de la rangée de tri. `src/lib/librarySearch.ts` tient la correspondance, séparée de l'affichage pour être vérifiable seule : les deux textes sont ramenés en minuscules, privés de leurs accents et de leur ponctuation, puis chaque mot tapé doit se retrouver quelque part — pas forcément dans l'ordre ni côte à côte. « kalk 2005 » trouve donc `01-paul_kalkbrenner-gebrannt-2005.mp3`, et « gebrannt » trouve *Gebrännt*. La recherche porte sur l'artiste, le titre, le nom de fichier et le chemin complet, ce dernier parce qu'on se souvient parfois du dossier plutôt que du morceau. L'album n'y est pas : la trame `TALB` n'est pas lue et aucune colonne ne la conserve, si bien que l'ajouter serait un chantier d'étiquettes et non de recherche. Le tri s'applique avant le filtre, l'ordre dépendant de la place d'un morceau dans la timeline et non de ce qu'on cherche. Rien n'est retenu d'une session à l'autre : rouvrir le programme sur une bibliothèque amputée sans savoir pourquoi serait le pire des services.

Le Clip EQ porte **deux** cloches paramétriques et non une. Elles sont identiques et appliquées l'une après l'autre; deux cloches en série additionnent leurs courbes, donc l'ordre entre elles ne s'entend pas et n'est fixé que pour que le dessin et le son désignent la même. L'ajout n'a demandé **aucune migration** : `eq_settings` est du JSON dans une colonne TEXT, si bien qu'un projet antérieur relit une seconde cloche absente comme une cloche neutre.

Le graphe de cette fenêtre ne montre que les filtres. Il incluait le gain du clip dans la courbe tout en plaçant la poignée de la cloche sans lui : deux références pour un même dessin. Sur un clip remonté de cinq décibels, la courbe partait donc à +5, plafonnait au sommet du cadre dès que la cloche dépassait +1 et se dessinait plate, pendant que la poignée continuait de monter — on croyait l'égaliseur à bout de course alors que rien ne le bornait. La capacité n'était pas en cause : gain et cloche sont limités séparément, +12 et +6 dB, et le moteur les additionne. Un gain est un niveau, pas un filtre; le cadre garde sa pleine amplitude quel que soit le réglage de sortie.

Les réglages de la boîte de bounce — limiteur et format — sont écrits **aux deux sorties de la boîte**, et non au seul lancement d'un rendu. Ce sont des réglages de chaîne, ajustés bien avant qu'on exporte quoi que ce soit; ne les enregistrer qu'en bouçant faisait perdre au redémarrage tout ce qu'on avait posé puis annulé.

La reprise d'une bibliothèque héritée ne s'applique **que** dans les données applicatives. `adopt_legacy_library` existe pour une installation qui a survécu au changement de nom du programme — Tauri dérive le dossier de données de l'identifiant, donc renommer l'application le fait pointer ailleurs. Sa seule garde était « pas de base à l'arrivée », ce que tout dossier portable neuf remplit : la migration ne s'exécutait pas une fois mais à chaque copie de l'exécutable, et y ressuscitait une bibliothèque qu'on croyait avoir laissée derrière. Copier le programme dans un dossier vide doit donner une bibliothèque vide; c'est la promesse du portable, et c'était exactement ce que cette routine ne tenait pas. Aucune version publiée n'a jamais écrit sa base dans les données applicatives — `media_root` est antérieur à la 1.0.0 — donc seul un poste ayant fait tourner une build de développement pouvait être touché.

La moitié basse d'une enveloppe de volume suit une loi de fader et non une règle graduée. Elle répartissait quarante décibels également sur la course : régulier à l'œil, faux à l'oreille. À mi-course on était à − 20 dB, soit un dixième de l'amplitude là où l'on attend « moitié moins fort »; un dixième de course coûtait déjà quatre décibels, donc la retouche fine sous l'unité était impossible; et le dernier quart courait de − 30 à − 40 dB, une zone inaudible dans un mix. La position est maintenant élevée au carré (`VOLUME_TAPER`), ce qui place la mi-course à − 10 dB — la valeur d'un fader normalisé — et rend la résolution dix fois plus fine près de l'unité. C'est un changement de **dessin** seulement : le moteur reçoit toujours des décibels et un projet enregistré sonne à l'identique, ses nœuds étant simplement redessinés plus haut. Effet de bord assumé : sous l'unité la courbe est plus fine que le dixième de décibel affiché, donc les deux premiers pour cent de la course lisent 0,0 dB — un cran d'unité de deux pixels, qui permet d'y revenir sans viser.

Le sidechain distingue trois rôles, et non deux. La clé faisait plonger **tout** ce qu'elle recouvrait, si bien que la configuration la plus utile à trois pistes — la source, un clip qui pompe, un troisième intact — était inexprimable. Lequel épargner relève du mix et rien ne permet de le deviner : `SidechainRole` porte donc `None`, `Key` et `Ducked`, et la touche de chaîne les parcourt dans cet ordre. La clé reste exclusive quand les receveurs ne le sont pas, et un clip ne peut pas être les deux — la source s'entendrait pomper elle-même. Le schéma 38 ajoute `ducks_under_key`, neutre pour un clip neuf; la migration met les clips existants à 1, un changement de règle ne devant pas réécrire le son de ce qui est déjà fait. Un projet antérieur, où le champ est absent, se relit de même avec tous ses clips receveurs.

Un clip cuit peut être séparé, et c'est **son fichier cuit** qu'on sépare. La cuisson passait avant tout le reste dans le choix de la source audio, sans condition : sur un clip cuit, `VOX` allumait sa touche sans rien changer à ce qu'on entend, et lançait au passage une séparation de plusieurs minutes dont le résultat n'était jamais lu. Séparer la source n'aurait rien réparé — cette voix-là n'a pas les effets qu'on vient de cuire. Le fichier cuit, lui, les porte, et sa voix est le même son une voix plus loin. Les deux jeux coexistent donc, distingués par `clip_stems.from_bake` : un clip cuit joue le stem tiré de sa cuisson, un clip nu celui tiré de son morceau, et le graphe suit la même règle. Décuire retire les stems de la cuisson — ils décrivent un fichier qu'on ne joue plus — et laisse intacts ceux du morceau; si la source n'a pas la voix que le clip jouait, le clip revient au morceau entier plutôt que de garder une touche allumée qui ne décrit plus rien. Les fichiers séparés portent des noms distincts selon leur origine, sans quoi le second effacerait le premier sur le disque.

Un clip peut être **bouclable**, par sa touche `∞`. C'est un état et non une action : tant qu'il dure, les deux poignées cessent de rogner et allongent la boucle de part et d'autre du motif, lequel reste décrit par le rognage. Éteindre la boucle rend donc le clip exactement tel qu'il était, et remet les débordements à zéro — garder une longueur qu'on ne voit plus serait une mémoire cachée dont on ne se méfie qu'une fois.

La répétition n'a pas lieu à l'intérieur d'une voix. `loop_tiles` déplie la boucle en clips de rendu consécutifs à la construction du plan : le moteur ne voit que ce qu'il sait déjà jouer, et le son est celui de copies posées à la main. Boucler dans la voix aurait demandé de recoudre le fenêtrage WSOLA au point de bouclage, à chaque tour. Les pavés sont calés pour qu'un d'eux tombe exactement sur le motif d'origine, sans quoi allonger d'un côté déplacerait ce qu'on entend de l'autre; ceux des extrémités sont partiels, ce qui n'est qu'un rognage de plus. `loopTurns`, côté interface, est le miroir exact de `loop_tiles` et doit le rester : ce qu'on voit et ce qu'on entend sont deux lectures du même découpage, et deux carrelages qui divergent donnent une waveform qui ment.

Un clip peut être coupé seul, par sa touche `M`. C'est une décision de mix qui appartient au clip, là où le `MUTE` de la voie répond à une autre question et emporte les clips voisins. Un clip coupé n'entre pas dans le plan de rendu — ni décodeur ouvert, ni cycle dépensé pour du silence, et rien dans le bounce — mais **compte toujours dans `end_beat`**. C'est la condition pour que la carte de tempo du transport et celle du rendu continuent de concorder : `project_timing` compte tous les clips, et un plan qui s'arrêterait plus tôt ferait perdre au transport, silencieusement, le suivi des éditions en cours de lecture.

`duplicate_clip` essaie quatre places et prend la première libre : la voie du dessous aux mêmes temps, celle du dessus, puis collé à droite et collé à gauche sur la même voie. L'ordre vient d'un principe unique — ne rien déplacer. Une copie sur une voie voisine ne consomme aucune place sur l'axe du temps; les deux autres en consomment, donc elles passent après. Le pas latéral est l'étendue du clip **rognée**, arrondie à la mesure supérieure : les ancres sont toutes des multiples de `BEATS_PER_MEASURE`, et une copie posée hors grille ne pourrait plus être ramenée à sa place par un glissement. On ne cherche pas au-delà de l'accolement, parce qu'une copie qui part se poser hors de l'écran n'est pas ce qu'on a demandé en cliquant sur ce clip-là; l'échec est un message. `duplicate_placements` est isolée de la base pour que cette arithmétique de mesures se teste seule.

La copie emporte ce qui appartient au clip — égalisation, rognage, voix choisie, stems séparés, cuisson — et rien de ce qui appartient à la voie. Volume, panoramique, filtres et passages d'effets ont été tracés à un endroit d'une piste, pas sur un clip : les recopier écrirait par-dessus ce qui est déjà là où la copie atterrit. Une exception mérite d'être nommée : le `removed` d'une cuisson est réécrit à vide sur la copie. Il ne sert qu'à rendre à la voie l'automation que la cuisson lui a prise, et la copie n'en a pris aucune; le recopier tel quel ferait qu'un `UNBAKE` sur la copie effacerait l'automation de l'originale pour la réécrire ailleurs.

Le décodage MP3 passe par `rodio::Decoder`, donc par `symphonia-bundle-mp3`. Une sonde comparative (`symphonia_agrees_with_a_reference_decoder`, en `#[ignore]` dans `audio/bounce.rs`) mesure ce chemin contre ffmpeg, décodeur écrit indépendamment, sur un même MP3 CBR 320. Résultat sur un matériel poussé à −3,1 dBFS : **décalage de zéro trame** — le retard d'encodeur inscrit par LAME est honoré à l'identique, donc la grille de temps ne glisse pas à l'import — et un écart RMS de 5,4 × 10⁻⁷, soit 1,8 % d'un pas de quantification seize bits. Les deux décodeurs ne divergent jamais au-delà d'une décision d'arrondi. La question était posée après qu'un décodeur externe eut faussement montré une perte dans le grave; elle est réglée par la mesure, et la sonde reste pour pouvoir la reposer.

La même mesure a mis au jour un rabotage. `symphonia-bundle-mp3` 0.5.5 termine son banc de filtres de synthèse par un `clamp(-1.0, 1.0)`, alors qu'un décodage MP3 dépasse la pleine échelle : le codec ne reconstruit pas les crêtes exactement. Ces dépassements sont donc écrêtés à l'import. L'ampleur mesurée est de dix échantillons sur 705 600 — 0,0014 % — sur un fichier volontairement limité à −0,01 dBFS, et ce qui disparaît est de l'énergie fabriquée par le codec, absente de l'enregistrement d'origine. C'est pourquoi rien n'est fait : Symphonia 0.6 a retiré ce `clamp`, mais y basculer le décodage demanderait un adaptateur pour la source de lecture de rodio et une passe complète sur la chaîne audio, pour récupérer un dépassement d'artefact que le limiteur reprendrait de toute façon.

Symphonia 0.5.5 est le décodeur de Rodio pour la lecture et la collecte des waveforms et enveloppes. Le tracker appris passe, lui, par `BeatThis::analyze_file`, qui utilise Symphonia 0.6; les deux chemins restent distincts. Le repli d’analyse utilise les enveloppes collectées par Rodio.

L’import accepte MP3, WAV et FLAC, sans conversion des originaux. `audio::metadata::SUPPORTED_AUDIO_EXTENSIONS` gouverne la découverte récursive et la validation du décodeur commun `open_audio_decoder`; le sélecteur de fichiers propose ces trois extensions. Le codec FLAC est activé dans Rodio. Les tags MP3 conservent le lecteur ID3 existant; les tags WAV INFO et FLAC Vorbis passent par le lecteur de métadonnées de la même version de Symphonia que Rodio, avec une limite de 16 Mio et sans charger les pochettes. Le marqueur historique `id3_scanned` couvre désormais ce rattrapage de tags générique, sans changement de schéma. Les projets conservent les chemins, noms, tags et waveforms des trois formats.

Un portable ne se construit jamais avec `cargo build` seul : Rust y produit correctement l'exécutable, mais Tauri ne reçoit pas son contexte `build` et l'application peut conserver `devUrl` (`127.0.0.1:1420`) au lieu de charger `frontendDist`. La commande de distribution est `node_modules\\.bin\\tauri.cmd build --no-bundle -f embed-resources`; elle exécute d'abord le build Vite puis embarque `dist` dans l'exécutable.

**Le GPU a ensuite été mis hors de cause par la mesure.** Le relevé du 2026-07-31, inspecteur ouvert sur la machine de développement, donne 535 contre 541 ms de rendu par seconde entre `--gpu-safe` et `--gpu` : moins de deux pour cent d'écart. Le moteur n'était pas le problème, et remettre l'accélération n'aurait rien gagné. Le flash observé le 2026-07-29 était réel, mais il ne représentait pas le coût, seulement un artefact visible; la charge venait d'ailleurs, et la section du 2026-08-02 dit d'où.

## Le tempo change sur les temps — 2026-08-03

La rampe entre deux cibles de BPM était **continue** : `bpm_at_beat` renvoyait
une interpolation linéaire évaluée à n'importe quel endroit, donc le tempo
différait d'un échantillon au suivant. C'était juste au sens mathématique, et
faux au sens musical.

**Ce que ça produisait.** Le ratio d'étirement de chaque clip bougeait en
permanence. Sur un seul morceau, on entendait la vitesse glisser — un
accelerando que la musique enregistrée ne fait jamais. Sur deux clips
superposés, chacun était étiré par un ratio différent et mouvant : leurs
transitoires dérivaient l'une contre l'autre au lieu de rester verrouillées,
ce qui est exactement le contraire de ce qu'on cherche en mixant.

**Le principe qui corrige.** Un changement de tempo au milieu d'un temps est à
nu. Un changement à la **frontière** d'un temps est masqué par la transitoire
qui s'y trouve. Le tempo est donc désormais constant à l'intérieur d'un temps et
ne change qu'à son bord : la rampe est échantillonnée au début de chaque temps
entier et tient jusqu'au suivant.

Une ancre posée sur un temps entier est honorée exactement. Une ancre posée
entre deux temps voit son changement prendre effet à la frontière suivante — ce
qui est le comportement voulu, et non une approximation subie.

**Ce que ça coûte en calcul, et pourquoi une table.** Un temps dure exactement
`60 / bpm`, mais ce BPM change d'un temps à l'autre le long d'une rampe : la
somme des durées n'a pas de forme close, contrairement à l'intégrale
logarithmique qu'elle remplace. Elle est donc accumulée **une fois par édition**
dans `beat_seconds`, et relue par dichotomie.

Ce détail n'est pas un raffinement. `beat_at_seconds` est appelée depuis
`source_position_at_timeline_frame`, sur le chemin audio, une fois par grain
WSOLA — quelques centaines de fois par seconde et par clip. Une boucle sur les
trente mille temps d'un long mix y aurait coûté ce que la recherche WSOLA a déjà
coûté une fois cette semaine : une régression audible, trouvée après coup.

**Les trois fonctions doivent changer ensemble.** `bpm_at_beat`,
`seconds_at_beat` et `beat_at_seconds` décrivent un seul modèle. Quantifier la
première en laissant les autres intégrer une rampe continue ferait diverger la
cadence réellement jouée de la position calculée — une panne silencieuse, de la
même famille que les deux cartes de tempo divergentes du handoff.

## Ce que coûte une image — mesures du 2026-07-31 au 2026-08-02

Trois jours de relevés sur la machine de développement, inspecteur ouvert,
parce qu'une interface jugée « inacceptable » avant une v1.0 ne se corrige pas
au raisonnement. La leçon de méthode précède les correctifs : **les deux
hypothèses formulées sans mesure étaient fausses toutes les deux**, et les cinq
défauts trouvés l'ont été par le profileur, jamais par déduction.

### Une propriété personnalisée invalide tout son sous-arbre

C'est le mécanisme central, et il s'est présenté **trois fois** sous des formes
différentes. Changer une propriété personnalisée sur un élément oblige le
navigateur à recalculer le style de chacun de ses descendants, puisque
n'importe lequel pourrait la lire. Une propriété ordinaire — `transform`,
`background-size`, `left` — n'invalide que l'élément qui la porte.

| propriété | posée sur | changeait | coût mesuré |
|---|---|---|---|
| `--timeline-follow-offset` | l'ancêtre de toute la timeline | 20 fois/s | **36,4 %** du fil |
| `--measure-width` | chaque voie, ancêtre de ses clips | à chaque zoom | non isolé |
| `--anchor-offset` | chaque clip, ancêtre de sa waveform | à chaque zoom | non isolé |

Aucune n'est remplacée par une astuce : la première devient une transformation,
la deuxième un `background-size` sur une tuile large d'une mesure, la troisième
un `left` écrit sur l'ancre elle-même — le seul descendant qui la lisait.
`--beat-width`, écrite sur deux éléments par voie à chaque zoom, n'était lue par
aucune règle.

**Plus aucune propriété personnalisée n'est écrite depuis React**, et c'est une
invariante à tenir. Elle se vérifie d'une commande :

```
grep -rn '"--[a-z-]*":' src/
```

### Lire la mise en page force le navigateur à la recalculer

Un `useLayoutEffect` sans dépendances vérifiait à chaque rendu que le
`scrollLeft` natif de la timeline valait bien zéro. Lire `scrollLeft` oblige le
navigateur à recalculer style et mise en page sur-le-champ, avant de pouvoir
répondre — et comme le rendu venait d'écrire des styles, il n'avait rien en
réserve. **188 ms par seconde**, soit un cinquième du fil principal, pour
vérifier une valeur qui ne bouge presque jamais.

L'`overflow` étant déjà `hidden` des deux côtés, il ne reste qu'un défilement
provoqué par le navigateur lui-même quand il met un enfant au premier plan, et
l'évènement `scroll` dit exactement quand cela arrive. Un zoom remet le décalage
à zéro par une **écriture seule**, qui n'interroge pas la mise en page.

La même vérification exhaustive s'impose ici :

```
grep -rn "getBoundingClientRect\|offsetWidth\|clientWidth\|scrollLeft" src/
```

Les lectures situées dans un gestionnaire de pointeur sont saines — une par
geste, et il faut bien convertir un pointeur en beat. Ce sont celles qui vivent
sur le chemin de chaque rendu qui coûtent.

### Ne construire que ce qui se voit

Trois structures étaient bâties sur toute la largeur du mix, qui peut atteindre
soixante-dix mille pixels, pour un écran qui en montre neuf cents.

- **Les waveforms.** Mesuré sur un morceau de six minutes au zoom ordinaire :
  seize mille colonnes, un million six cent mille caractères de chemin,
  vingt-six millisecondes par clip et par cran de zoom. Un bloc de largeur fixe
  glisse par pas de 256 px — deux bords s'alignant chacun pour soi franchissaient
  la grille à des moments différents, et la tranche changeait deux fois par pas.
  Le niveau de la pyramide reste choisi sur la largeur **totale** du clip : le
  choisir sur la tranche donnait un escalier.
- **Les marqueurs de mesure**, coupés à la fenêtre élargie d'un pas.
- **Les courbes d'automation** — volume, panoramique, filtre. Le découpage garde
  **un nœud de chaque côté** de la fenêtre : couper au bord donnerait une pente
  calculée depuis le bord, et la ligne ne passerait plus où elle passe. Les
  extrémités restent ancrées à 0 et à la largeur totale, un segment plat ne
  coûtant rien.

### Le transport hors du cycle de rendu

La position de lecture est interrogée vingt fois par seconde. Tant qu'elle
vivait dans un `useState`, chacune de ces réponses re-rendait l'application
entière — pour déplacer deux éléments. Elle passe par `liveTransport`
(`src/lib/liveTransport.ts`), un émetteur auquel on s'abonne : la translation du
contenu, la tête de lecture et le curseur de la barre sont écrits directement
dans le DOM. Un rendu n'est redemandé qu'au franchissement de 192 px, le pas en
deçà de la marge que les waveforms se gardent.

Effet de bord qui vaut d'être noté : une action déclenchée au clavier lit
désormais la position **au moment du geste** et non celle du dernier rendu. Elle
était juste par accident, parce que l'état se rafraîchissait vingt fois par
seconde; elle l'est maintenant par construction.

### Un objet neuf empêche React de s'arrêter

`updateSmartCursor` écrivait deux objets neufs dans l'état à chaque mouvement du
pointeur. Le pointeur bouge plus de cent fois par seconde, l'outil ne change
qu'en franchissant une frontière — mais un objet neuf n'est jamais égal au
précédent, donc le panneau entier était re-rendu à la fréquence de la souris, et
les trois jeux de courbes reconstruits avec lui. **43 % du fil principal.** Rien
n'est écrit tant que rien ne change, et les courbes sont mémorisées.

### Ce que le profileur peut dire, et ce qu'il faut pour l'entendre

Le paquet de production est minifié : le premier poste s'affichait comme
`(anonymous)`, ce qui ne nomme rien. Un build de diagnostic non minifié le
nomme, au prix d'un frontend plus lourd :

```
npx vite build --minify false --sourcemap
npx tauri build --no-bundle -f embed-resources --config src-tauri/tauri.diagnostic.conf.json
```

`src-tauri/tauri.diagnostic.conf.json` ne fait que quatre lignes et n'est versionné que pour cette recette : il vide `beforeBuildCommand`, faute de quoi Tauri refabrique un frontend minifié par-dessus celui qu'on vient de produire lisible, et le profileur retombe sur `(anonymous)`.

sans quoi `beforeBuildCommand` refait un frontend minifié par-dessus.

Deux pièges de lecture méritent d'être consignés. **Un nom peut désigner son
voisin** : le profileur a un jour attribué 43 % à `panNodeY`, trois opérations
arithmétiques, parce que V8 l'avait inlinée dans la fonction qui l'appelait.
**Et l'attribution à une position dans le paquet vaut mieux qu'un total** :
c'est elle, et rien d'autre, qui a trouvé la lecture de `scrollLeft`, invisible
autrement puisqu'elle ne ressemble pas à du travail.

Enfin, les totaux ne se comparent qu'entre scénarios semblables. Plusieurs
relevés de cette série ont été faits sur des sessions différentes et ne
permettent aucune conclusion — c'est la limite qu'il a fallu reconnaître avant
de pouvoir avancer.

## État de référence technique — audit du 2026-08-03

Le projet porte maintenant le nom **MixCanvas**. Il s'est auparavant appelé
EZ-DJ, puis BeatForge. Les trois manifestes applicatifs portent la version
**1.5.1** depuis le 2026-08-14; la 1.5.0 datait de la veille et la 1.0.0 du
2026-08-04. Le saut de 1.0 à 1.5 était délibéré : les effets joués ne sont pas
un ajout de plus, ils ouvrent une seconde façon de travailler à côté de
l'automation dessinée. La numérotation
des jalons ci-dessous est restée celle du développement — elle raconte l'ordre
dans lequel les choses ont été construites, et n'a jamais suivi la version du
paquet.

L'application demeure organisée en deux moitiés :

- React 19, TypeScript 7 et Vite 8 pour l'interface;
- Tauri 2 et Rust 2024 pour la persistance, l'analyse, le transport et tout le
  chemin audio;
- SQLite embarqué, en schéma **34**, pour la session courante;
- JSON versionné, au format `mixcanvas-project` version **1**, pour les fichiers
  `.mixcanvas`;
- soixante-et-une commandes Tauri enregistrées comme frontière IPC.

Les responsabilités principales sont les suivantes :

- `src/App.tsx` orchestre l'état de l'application et les appels IPC;
- `src/components/TimelinePanel.tsx` porte les gestes et la géométrie
  interactive de la timeline;
- `src/lib/` contient les règles TypeScript pures et testables;
- `src-tauri/src/timeline.rs` est l'autorité sur la géométrie persistée des
  clips et des automations;
- `src-tauri/src/audio/timeline.rs` construit et joue le plan audio en temps
  réel;
- `src-tauri/src/library.rs` détient le schéma, ses migrations et le cache
  d'analyse;
- `src-tauri/src/project.rs` sérialise et restaure les fichiers de projet;
- `src-tauri/src/audio/stems.rs` réalise la séparation voix/instrumental.

La concentration de code est le principal risque structurel actuel :
`TimelinePanel.tsx`, `timeline.rs`, `audio/timeline.rs` et `app.css` portent
chacun plusieurs milliers de lignes. Une modification doit donc d'abord
chercher la règle existante et sa contrepartie de l'autre côté de l'IPC. Il ne
faut pas extraire ces fichiers mécaniquement pendant une correction audio ou
visuelle; les scissions devront suivre des frontières de responsabilités
testables.

État vérifié le 2026-07-28, application fermée :

- `tsc --noEmit` passe;
- Vitest passe : 23 fichiers, 179 tests;
- `cargo test` passe : 139 tests, 4 tests ONNX ignorés explicitement;
- `cargo fmt --check` et Clippy avec `-D warnings` passent;
- la production frontend Vite se construit;
- aucun commit Git n'existe encore, donc cet audit décrit une photographie et
  non une évolution vérifiable par historique.

## État d'implémentation

### Jalon 0.0.1 — Preview audio native

Le premier flux vertical est implémenté :

1. l'utilisateur ouvre le sélecteur natif de fichiers;
2. seuls les fichiers MP3 sont proposés et acceptés;
3. Rust ouvre le fichier et Symphonia le décode en streaming;
4. le moteur initialise la sortie audio Windows à la demande;
5. Rodio transmet les échantillons float32 à CPAL;
6. l'interface pilote Play, Pause, le retour au début et le déplacement dans le fichier avec des commandes Tauri;
7. une barre de progression interactive transmet une position bornée à la durée du morceau;
8. l'interface affiche la durée, la position, la fréquence d'échantillonnage, le nombre de canaux et l'état de lecture.

La Preview demeure séparée du futur transport de la timeline. Le fichier n'est jamais modifié et l'audio décodé au complet n'est pas conservé en mémoire.

### Jalon 0.0.2 — Bibliothèque MP3 persistante

Le second flux vertical est implémenté :

1. l'utilisateur peut sélectionner plusieurs MP3 ou un dossier;
2. les sous-dossiers sont explorés récursivement sans suivre les liens symboliques;
3. chaque MP3 valide est décodé suffisamment pour obtenir sa durée, sa fréquence d'échantillonnage et son nombre de canaux;
4. les entrées sont enregistrées dans une base SQLite locale avec un chemin normalisé empêchant les doublons;
5. la liste est restaurée automatiquement au prochain démarrage;
6. l'existence de chaque fichier est revérifiée lors de la lecture de la bibliothèque;
7. chaque ligne pilote la Preview existante sans créer un second moteur audio;
8. retirer une entrée supprime uniquement la référence SQLite et ne touche jamais au MP3.

L'exploration des dossiers, le décodage des métadonnées et l'écriture en lot s'exécutent dans une tâche bloquante dédiée afin de ne pas immobiliser le thread principal de l'interface. Une seule importation peut modifier la bibliothèque à la fois.

La base est enregistrée sous le nom `library.sqlite3` dans `MixCanvas Files`, le dossier posé **à côté de l'exécutable** qui reçoit tout ce que le programme écrit. Un exécutable placé là où il n'a pas le droit d'écrire se replie sur le dossier de données applicatives de l'identifiant `ca.mixcanvas.app`, parce que refuser de démarrer serait pire. Les dépendances de compilation restent dans le dépôt; cette base constitue une donnée utilisateur produite à l'exécution.

### Jalon 0.0.3 — Analyse BPM et beatgrid

Le troisième flux vertical est implémenté :

1. chaque nouveau morceau est analysé automatiquement après son importation; l'utilisateur peut aussi lancer une réanalyse ou analyser toute l'ancienne bibliothèque;
2. le MP3 est décodé en streaming sans conserver tout le signal PCM;
3. le moteur calcule une enveloppe d'énergie à 100 Hz puis une enveloppe d'attaques avec seuil adaptatif;
4. une autocorrélation normalisée cherche une périodicité entre 70 et 190 BPM;
5. les harmoniques de la période contribuent au classement afin de stabiliser l'estimation;
6. dans l'algorithme initial, chaque beat prédit était rapproché d'une attaque locale; le jalon 0.0.10 remplace cette série déformable par une période globale uniforme;
7. le BPM final, la confiance, le premier beat détecté, toutes les positions et les crêtes stéréo sont enregistrés dans SQLite;
8. l'interface affiche les états Non analysé, Analyse, Analysé ou Erreur et permet une réanalyse.

Une seule série d'analyses peut s'exécuter à la fois. Le calcul est envoyé dans une tâche bloquante dédiée; la Preview et l'interface demeurent disponibles. Les modifications SQLite sont courtes et protégées séparément du décodage audio.

La version 0.0.3 vise les morceaux électroniques à tempo stable. Elle détecte une origine de pulsation, pas encore le premier temps d'une mesure de quatre temps. La distinction downbeat/mesure et les corrections manuelles sont donc explicitement reportées au prochain jalon.

### Jalon 0.0.4 — Correction non destructive de la beatgrid

Le quatrième flux vertical est implémenté :

1. l'utilisateur ouvre l'éditeur en cliquant sur le BPM d'un morceau analysé;
2. il peut saisir un BPM, le diviser ou le multiplier par deux;
3. Tap 1 enregistre le premier temps de mesures successives et ajuste une grille rigide à partir de quatre mesures au minimum;
4. la Preview du morceau sert de repère auditif pour placer le premier beat;
5. la position courante, idéalement après une Pause sur l'attaque, peut être capturée en millisecondes;
6. la correction est enregistrée séparément du BPM, du premier beat et des positions automatiques;
7. la grille effective est calculée à partir du BPM manuel et du premier beat manuel;
8. « Restaurer l'automatique » supprime uniquement la correction et réactive immédiatement l'analyse originale.

Le schéma 3 ajoute `manual_bpm` et `manual_first_beat_ms`. Il ne duplique pas les milliers de positions corrigées : puisque la version 0.1 suppose un tempo source constant, elles peuvent être dérivées de ces deux valeurs. La future timeline devra demander la grille effective à une abstraction interne plutôt que lire directement `track_beats`.

Le flux manuel sépare maintenant trois responsabilités. Tap 1 donne à la fois la période approximative et la phase musicale : chaque pression désigne le premier temps de la mesure suivante, donc les indices de beat `0, 4, 8, 12…` sont connus sans demander à l'utilisateur de compter ou saisir le nombre de mesures. « Snap to beat » relance ensuite l'ajustement audio dans une fenêtre étroite autour de ce BPM et produit une grille rigide précise; la position de premier temps issue des taps est calée sur le beat le plus proche de cette nouvelle grille. L'origine fournie par le modèle n'est utilisée que comme phase de pulsation : le beat choisi par l'utilisateur demeure le `1`, même si le modèle classe une autre phase de mesure comme downbeat. Enfin, « Save Correction » enregistre littéralement le BPM et le premier temps affichés, sans les recaler une seconde fois sur l'ancienne analyse automatique. Cette séparation est essentielle lorsque l'analyse à corriger est précisément celle qui s'est trompée.

Les corrections sont bornées entre 40 et 300 BPM et le premier beat ne peut pas dépasser la durée du morceau. Une réanalyse remplace le résultat automatique, mais conserve la correction manuelle jusqu'à sa restauration explicite.

### Jalon 0.0.5 — Première timeline musicale persistante

Le cinquième flux vertical est implémenté :

1. un morceau analysé peut être glissé de la bibliothèque vers une première piste stéréo, ou ajouté à la suite par un clic;
2. la position déposée est convertie en beat entier et vérifiée de nouveau par Rust avant son enregistrement;
3. le BPM du premier clip initialise le tempo global du projet;
4. chaque clip est dessiné selon sa durée musicale source, avec une ligne distincte indiquant son premier beat;
5. le clip peut être déplacé horizontalement et reste calé sur des beats entiers;
6. le pré-roll situé avant le premier beat est conservé et ne peut pas être déplacé avant le début du projet;
7. le BPM du projet peut être saisi ou obtenu avec Tap Tempo;
8. les clips, leur piste et leur beat d'ancrage sont restaurés automatiquement au redémarrage.

Le schéma 4 ajoute `project_settings` et `timeline_clips`. Le champ `anchor_beat` représente le beat du projet où tombe le premier beat de la source; il ne représente pas le début physique du MP3. La géométrie affichée est dérivée à la lecture avec les formules suivantes :

- `pre_roll_beats = first_beat_ms × bpm_source / 60 000`;
- `visual_start_beat = anchor_beat - pre_roll_beats`;
- `duration_beats = duration_ms × bpm_source / 60 000`.

Les valeurs effectives corrigées de BPM et de premier beat sont utilisées. Une correction de beatgrid met donc à jour la géométrie sans réécrire les clips. Le retrait individuel d'un morceau exige qu'il n'ait plus de clip dans la timeline et ne touche pas au fichier source.

Le jalon 0.0.5 a d'abord validé l'édition musicale et une horloge de transport silencieuse. Une piste est exposée maintenant afin de valider la mécanique avant sa généralisation aux trois pistes prévues pour la version 0.1.

L'interface desktop 0.0.5 est organisée comme un poste de travail occupant exactement la fenêtre :

- la timeline est la surface centrale et absorbe l'espace disponible;
- la bibliothèque demeure dans un panneau latéral droit de largeur bornée;
- la Preview est un transport compact sous la timeline;
- l'éditeur de beatgrid apparaît en superposition et ne modifie pas les dimensions du poste de travail;
- le document principal ne défile jamais; la bibliothèque possède son propre défilement vertical et la timeline son propre défilement horizontal.

Le zoom de timeline va jusqu'à 96 pixels par beat. Sa borne minimale vaut le plus petit de 4 px/beat et de `0,88 × largeur_visible / longueur_totale_en_beats`, pour montrer tous les clips même dans un projet de plusieurs heures. Sous un pixel par beat, la grille détaillée est masquée et seuls les repères de mesure suffisamment espacés demeurent lisibles. Le zoom conserve le suivi centré tant que la timeline déborde et passe à une vue fixe du projet dès qu'il tient en entier.

Le transport principal Play/Pause est fonctionnel depuis le 19 juillet 2026. Avant qu'un rendu audio soit chargé, son état fait autorité dans Rust et utilise une horloge monotone pour convertir le temps écoulé en beats selon le BPM du projet. Un clic sur la règle ou la piste repositionne le playhead; la barre d'espace bascule Play/Pause lorsque le focus n'est pas dans un champ ou un bouton. Le transport revient au début lorsqu'on relance après la fin et se met automatiquement en pause à la borne finale du dernier clip.

Depuis le jalon 0.0.6, la sortie audio remplace l'estimation monotone comme autorité dès qu'un rendu est chargé. Le frontend interroge seulement sa position d'affichage; il ne calcule jamais lui-même l'avancement. Le polling lit directement le BPM et la borne finale par une requête SQLite agrégée, puis recadre le transport sur la position réelle du lecteur natif.

### Jalon 0.0.6 — Première lecture time-stretchée

Le sixième flux vertical rend la première piste audible :

1. Rust construit un plan de lecture immuable à partir des clips et des corrections de beatgrid effectives;
2. chaque occurrence ouvre un décodeur MP3 uniquement lorsqu'elle devient audible;
3. une petite fenêtre PCM circulaire conserve les quelques milliers d'échantillons nécessaires autour de la position source courante;
4. le facteur `bpm_source / bpm_projet` détermine la relation entre les positions source et projet;
5. une source temporelle maison par grains recouvrants calcule les échantillons demandés sans utiliser le varispeed de Rodio;
6. seuls les clips actifs à la position courante sont sommés dans le bus stéréo float32;
7. un gain de protection est déduit des pics possibles des clips qui se chevauchent et la sortie est bornée à 0,98;
8. Rodio consomme cette source à la volée et fournit la position faisant autorité pour Play, Pause et Seek.

La préparation synchrone vérifie seulement que chaque fichier distinct peut être ouvert; elle ne parcourt pas son contenu. Le décodeur alimente ensuite la fenêtre PCM pendant que Rodio consomme la source, comme il le fait déjà pour la Preview. Lors d'un Seek, le décodeur saute directement près de la position source requise et reconstruit uniquement cette petite fenêtre. Une signature couvre le BPM du projet, la géométrie des clips, les corrections source et les métadonnées des fichiers. Modifier le BPM ou déplacer une occurrence reconstruit une liste compacte de relations de lecture, sans redécoder le MP3 et sans recalculer les minutes audio antérieures. La Preview et la timeline ne jouent jamais simultanément et une seule sortie Windows demeure ouverte : démarrer l'une libère la sortie de l'autre tout en conservant sa position.

La lecture 0.0.6 ne rend plus la timeline en mémoire et sa consommation PCM ne dépend plus de la durée des chansons ou du projet. Elle accepte un projet constant de quatre heures maximum, une sortie interne stéréo à 44,1 kHz et des facteurs de time-stretch de 0,5× à 2×. Le futur tempo progressif fournira un ratio variant par bloc et intégrera cette variation pour conserver une correspondance déterministe entre temps source et temps projet. L'algorithme granulaire actuel privilégie une première validation fonctionnelle du beatmatching; sa qualité devra être évaluée avec les morceaux réels de l'utilisateur avant de figer le DSP. Le rendu complet de la timeline est réservé à un éventuel export audio, jamais à la lecture interactive.

### Jalon 0.0.7 — Waveforms stéréo réelles

Le septième flux vertical remplace le motif CSS des clips par le contenu réel de chaque MP3 :

1. le passage de décodage déjà requis par l'analyse BPM collecte simultanément 2 048 colonnes de crêtes;
2. chaque colonne conserve un minimum et un maximum signés pour le canal gauche et pour le canal droit;
3. les quatre séries sont normalisées par rapport au plus grand pic absolu du morceau;
4. les valeurs float32 sont encodées en blocs binaires little-endian dans SQLite afin de garder un cache compact;
5. la réponse de timeline transmet uniquement ces crêtes simplifiées à React, jamais des blocs PCM;
6. un composant SVG mémorisé dessine les deux canaux et n'est pas recalculé pendant l'avancement du playhead;
7. les morceaux analysés avant ce jalon sont tous rattrapés en arrière-plan dès leur présence dans la bibliothèque;
8. l'ajout et le déplacement des clips restent immédiats puisque le cache est préparé avant leur arrivée dans la timeline.

Le cache est reproductible et ne fait pas partie du projet créatif. Il ne participe ni au time-stretch, ni au mixage, ni à l'horloge audio. Une réanalyse remplace atomiquement la beatgrid et la waveform du morceau. Un nouvel import obtient sa waveform durant le même décodage que son analyse BPM automatique; au démarrage, une tâche distincte complète seulement les anciens morceaux dont le cache manque. Le jalon n'ajoute aucune dépendance : le décodeur MP3, SQLite et SVG déjà présents suffisent.

### Jalon 0.0.8 — Trois pistes stéréo

Le huitième flux vertical généralise la piste initiale sans modifier le modèle temporel :

1. la timeline expose trois rangées stéréo partageant la même règle, la même grille et le même playhead;
2. un morceau de la bibliothèque peut être déposé directement sur l'une des trois pistes;
3. un clip se déplace horizontalement par beats entiers et verticalement entre les pistes dans un seul geste;
4. Rust valide de nouveau une piste comprise entre 0 et 2 ainsi que le beat d'ancrage avant toute écriture;
5. l'ajout automatique à la suite cherche la fin du contenu de la piste choisie plutôt que la fin globale du projet;
6. SQLite sauvegarde ensemble `lane` et `anchor_beat`, et la migration 5 vers 6 conserve les clips existants sur la piste 1;
7. le plan audio transporte le numéro de piste dans sa signature afin que tout déplacement invalide correctement l'état préparé;
8. les clips actifs des trois pistes sont sommés à la demande dans le bus stéréo float32 existant.

Les pistes ne possèdent pas encore de gain ou de chaîne DSP. Leur numéro est néanmoins une donnée persistante dès maintenant afin que ces fonctions puissent être ajoutées sans changer la sémantique des clips.

### Jalon 0.0.9 — Contrôle des pistes et beatmatching vérifiable

Le neuvième flux vertical rend les fonctions de contrôle immédiatement testables :

1. chaque piste possède des boutons Mute et Solo minimalistes dont l'état est persisté;
2. les trois états sont réduits à un masque de pistes audibles, où Mute demeure prioritaire sur Solo;
3. ce masque est partagé atomiquement avec la source déjà placée dans la file audio;
4. Mute et Solo prennent donc effet pendant la lecture sans reconstruction ni redécodage;
5. chaque clip affiche explicitement `BPM source → BPM projet`;
6. le ratio de durée du time-stretch est calculé par `BPM source / BPM projet`;
7. Play attend désormais la fin d'une modification de BPM déclenchée par la perte de focus avant de préparer l'audio;
8. la barre compacte de Preview est un véritable contrôle de scrub qui conserve l'état Play/Pause pendant un déplacement.

Pour une source à 125 BPM et un projet à 120 BPM, le ratio de durée vaut `125 / 120 = 1,04166…`; chaque intervalle source de `60 / 125` seconde devient donc un intervalle de `60 / 120` seconde à la sortie. L'opération inverse est vérifiée de la même manière. Cette conversion ne corrige toutefois pas une mauvaise estimation du BPM source ou du premier beat : la beatgrid du morceau doit demeurer corrigible séparément.

### Jalon 0.0.10 — Mesures 4/4 et grille source stable

Le dixième flux vertical corrige la différence entre suivre une pulsation et effectuer un beatmatching musical :

1. l'autocorrélation estime une période globale et raffine cette période avec ses harmoniques ×2 et ×4;
2. les positions persistées sont régénérées à intervalle uniforme à partir de cette période; une attaque locale ne peut plus déplacer un beat puis entraîner les suivants;
3. les accents des quatre phases possibles sont comparés pour estimer le downbeat, c'est-à-dire le temps 1 d'une mesure 4/4;
4. le champ historique `first_beat_ms` représente désormais ce premier temps automatique ou sa correction manuelle;
5. le premier temps d'un clip se cale sur une frontière de mesure du projet, soit un multiple de quatre beats;
6. React affiche immédiatement ce snapping pendant le geste et Rust recalcule la même contrainte avant la sauvegarde;
7. la migration SQLite 7 vers 8 recale les ancres existantes sur la mesure la plus proche tout en réservant assez de place au pré-roll;
8. Mute et Solo résident dans une colonne fixe extérieure à la surface horizontale; ni le zoom ni le défilement des clips ne peuvent les masquer ou les superposer à un titre. Le libellé `Px`, Mute et Solo sont empilés verticalement dans 42 px afin de réserver le maximum de largeur à la timeline.

Depuis la version d'algorithme 2, le temps 1 n'est plus choisi sur l'enveloppe large bande mais sur une enveloppe de grave extraite pendant le même décodage, filtrée à 120 Hz sur deux pôles. La raison est propre au répertoire : en musique électronique le premier temps est le kick, mais un clap ou une caisse claire sur les temps 2 et 4 produit une attaque large bande plus grande que le kick — plus brillante, spectre plus étendu, saut d'énergie plus marqué. Décider sur le mix complet revenait donc à se caler sur le contretemps. Un morceau sans grave exploitable retombe sur le mix complet, qui reste alors la meilleure preuve disponible.

Le premier temps annoncé est le premier temps de la grille sur lequel le kick tape réellement. Un morceau électronique ouvre souvent sur une minute de nappes, de souffle ou de montée avant l'entrée de la batterie; ancrer la grille sur un point extrapolé en arrière dans cette intro donne un premier temps où rien ne joue, sans usage pour le beatmatching. La recherche se fait sur la grille elle-même — la force du kick est échantillonnée à chaque temps puis moyennée sur deux mesures — et non sur le niveau brut, afin qu'un kick d'intro plus discret que le drop compte quand même. Le seuil se mesure toutefois par rapport au niveau que le morceau tient ensuite : une montée porte couramment un kick très filtré, et un seuil relatif au plancher de bruit s'ancrerait dessus plutôt que sur le temps à partir duquel un DJ compte.

Cette règle remplace aussi la comparaison des quatre phases lorsqu'elle s'applique : quand la batterie entre après une intro, elle entre sur le temps 1, ce qui est un indice bien plus fort. Avec un kick sur les quatre temps, le temps 1 et le temps 3 portent le même accent grave et aucun vote ne peut les distinguer. La comparaison des quatre phases demeure pour les morceaux qui groovent dès leur premier temps.

La phase de la pulsation est cherchée sur un temps entier. Elle est périodique, et la borner autour de la première attaque significative supposait que cette attaque tombait elle-même sur un temps; une intro électronique commence souvent par autre chose. Le choix parmi les quatre phases combine l'accentuation moyenne et un vote par mesure, afin qu'un seul passage fort ne décide pas du morceau entier.

Depuis la version d'algorithme 3, cette autocorrélation maison n'est plus la
source principale. Un petit modèle Beat This! observe le morceau complet à
22,05 kHz et produit deux suites d'événements : beats et downbeats. Le modèle
n'est toutefois **pas** l'horloge du logiciel. Il peut manquer un beat dans un
breakdown, prendre une subdivision pour un beat supplémentaire ou résumer la
suite par une médiane imprécise; copier directement ses timestamps rendrait la
timeline non uniforme et ferait dériver tout ce qui suit une omission.

MixCanvas ajuste donc sa propre grille rigide aux observations :

1. le BPM médian du modèle — ou le Tap 1 multi-mesures dans l'éditeur — fournit seulement
   l'ordre de grandeur;
2. toutes les paires d'événements séparées de 2 à 16 secondes votent pour une
   période, leur écart étant divisé par le nombre entier de beats le plus
   plausible;
3. une médiane pondérée donne la période initiale sans laisser une omission
   isolée dominer;
4. les résidus `temps modulo période` choisissent la phase à la milliseconde;
5. chaque événement reçoit indépendamment son entier de grille le plus proche;
   pour un même entier, seul le plus proche est gardé;
6. une régression linéaire robuste retire successivement les écarts de plus de
   50, 30 et 20 ms, puis recommence jusqu'à stabilisation;
7. la timeline persistée est enfin régénérée à pas **strictement uniforme** à
   partir de la période et de la phase ajustées.

Une omission ne décale ainsi jamais les beats suivants. Le BPM est conservé au
millième plutôt qu'au centième : quelques centièmes paraissent négligeables
sur une mesure mais deviennent audibles après plusieurs minutes.

Les downbeats du modèle ne sont pas non plus copiés tels quels. Chacun vote
pour l'une des quatre phases de la grille rigide, avec un poids qui diminue
selon sa distance à cette grille. La phase gagnante définit le `1`; l'enveloppe
de grave existante choisit ensuite le premier `1` réellement musical après
l'introduction. Si les modèles sont absents ou si leurs observations ne
forment aucune grille stable, l'analyseur par autocorrélation de version 2
reste le chemin de secours.

Les modèles `beat_this_small.onnx` (environ 10 Mo) et
`mel_spectrogram.onnx` (environ 270 ko) font partie des ressources de
MixCanvas. L'inférence utilise RTen en Rust pur : aucun Python, serveur, VST ou
DLL additionnelle n'est requis. Le modèle complet de 83 Mo a été testé sur le
corpus de diagnostic et n'a pas amélioré les BPM; il n'est donc pas distribué.
Les licences et empreintes SHA-256 sont consignées dans
`THIRD_PARTY_NOTICES.md`.

`ANALYSIS_ALGORITHM_VERSION` existe des deux côtés — dans `src-tauri/src/analysis.rs` et dans `src/library/types.ts` — et les deux doivent être incrémentés ensemble, sans quoi un algorithme amélioré n'atteint jamais les morceaux déjà indexés.

La détection du temps 1 reste une estimation fondée sur les accents et peut être ambiguë dans une intro sans kick ou un arrangement syncopé. L'éditeur de beatgrid nomme donc explicitement « Premier temps (1) » et permet de le capturer depuis la Preview; cette valeur manuelle demeure prioritaire. Depuis 0.0.11, les analyses mises en cache sont relancées automatiquement lorsqu'une nouvelle version d'algorithme l'exige.

Le test musical de Gutes Nitzwerk et Jestrüpp a révélé une seconde limite distincte du snapping. Les ancres étaient bien congruentes à `0 modulo 4` et le moteur appliquait exactement le ratio calculé, mais l'analyse avait enregistré respectivement 127,60 BPM avec 24,2 % de confiance et 125,92 BPM avec 56,9 % de confiance. Les tempos de référence de ces éditions sont 128 et 126 BPM. Une grille uniforme fondée sur un BPM légèrement faux dérive nécessairement; le jalon 0.0.11 corrige cette période globale.

### Jalon 0.0.11 — Raffinement BPM à longue portée

Le onzième flux vertical rend l'analyse suffisamment précise pour que le time-stretch puisse conserver un beatmatching de plusieurs minutes :

1. l'autocorrélation courte entre 70 et 190 BPM fournit toujours une hypothèse robuste contre les erreurs de demi-tempo et double-tempo;
2. cette période initiale est ensuite confrontée aux attaques séparées de 8, 16, 32 et 64 beats;
3. à chaque échelle, une recherche bornée autour du retard prédit trouve le maximum de corrélation et applique une interpolation parabolique sous-frame;
4. la période raffinée à une échelle devient l'hypothèse de l'échelle suivante, ce qui mesure la cohérence de phase sur plusieurs minutes sans arrondir le BPM à un entier;
5. l'origine de pulsation est optimisée séparément autour de la première attaque significative en maximisant l'alignement pondéré de toute la grille;
6. la détection des accents 4/4 choisit ensuite le premier temps, puis les positions persistées sont régénérées avec l'unique période globale;
7. l'indice de confiance combine désormais la corrélation courte, la meilleure corrélation à longue portée et la séparation des candidats;
8. un outil de diagnostic local réutilise exactement l'analyseur de production afin de vérifier de vrais MP3 sans dupliquer l'algorithme.

Sur les fichiers de régression réels, la même exécution qui produisait 127,60 et 125,92 BPM produit maintenant 128,00 et 126,00 BPM. Gutes Nitzwerk passe de 779 à 781 positions de beats et conserve un premier temps à 371 ms. Jestrüpp obtient un premier temps à 9 565 ms; ce déplacement d'environ un beat corrige aussi sa phase de mesure automatique.

Le schéma SQLite 9 ajoute `analysis_version`. Chaque résultat enregistré porte la version de l'algorithme qui l'a produit. Au premier démarrage après une mise à niveau, React demande automatiquement une nouvelle analyse uniquement pour les morceaux dont le cache est ancien; le traitement reste dans la tâche bloquante existante, conserve les corrections manuelles et ne se répète pas aux démarrages suivants. Un nouvel import utilise directement la version courante.

### Jalon 0.0.12 — Édition de clips pendant la lecture

Le douzième flux vertical rend la construction du mix fluide sans abandonner l'autorité du moteur audio :

1. le bouton ↦ de la bibliothèque déduit sa prochaine destination du clip créé le plus récemment et alterne ainsi P1 → P2 → P3 de façon persistante; son ancre est la mesure 4/4 la plus proche du playhead plutôt qu'une fin de piste calculée automatiquement;
2. un glisser-déposer demeure explicite : le bouton capture le pointeur et MixCanvas mesure lui-même son déplacement, sans utiliser le drag-and-drop HTML que WebView2 refusait; après un seuil de 6 px, la coordonnée verticale choisit la piste et la rangée ciblée est surlignée;
3. la surface visible entière des trois pistes reçoit le dépôt, y compris au-dessus d'un clip existant; la position horizontale tient compte du défilement avant d'être convertie en mesure;
4. l'ajout et le déplacement horizontal ou vertical restent permis pendant Play, tandis que le BPM projet, le Tap Tempo, la beatgrid et la suppression structurelle demeurent verrouillés;
5. avant une écriture, Rust mémorise le BPM et la fin du plan audio actuellement actif; après l'écriture SQLite, il produit le nouveau plan compact;
6. le lecteur capture sa position audio courante juste avant de remplacer la source mise en file, puis reprend le nouveau plan à cette même position;
7. cette actualisation rapide ne vérifie ni ne décode de nouveau tous les MP3 : chaque occurrence conserve l'ouverture paresseuse et ne reconstruit qu'une petite fenêtre PCM lorsqu'elle devient audible;
8. le transport Rust est resynchronisé avec la nouvelle durée et la même position en beats; React reçoit ensuite le snapshot persisté pour l'affichage.

Le remplacement de la source active peut provoquer une discontinuité très brève au moment du geste, mais il ne produit aucun rendu intermédiaire et ne recalcule pas les minutes audio déjà jouées. Une future file de commandes audio par blocs pourra rendre cette permutation strictement sans coupure si les essais musicaux montrent que cela est nécessaire.

### Jalon 0.0.13 — Waveform DAW et zoom atomique

Le treizième flux vertical remplace l'empreinte globale simplifiée par une représentation destinée à l'édition précise :

1. le passage de décodage existant collecte jusqu'à 16 384 colonnes au lieu de 2 048, soit huit fois plus de précision sans conserver le PCM;
2. chaque colonne conserve les minimums, maximums et niveaux RMS des canaux gauche et droit;
3. les crêtes déterminent la normalisation commune; le corps RMS demeure donc visuellement comparable aux transients au lieu d'être normalisé séparément;
4. SQLite 10 ajoute les deux enveloppes RMS, invalide uniquement les anciennes waveforms et les régénère en arrière-plan depuis les MP3;
5. React construit une pyramide par réductions successives de moitié et conserve les extrema ainsi que l'énergie RMS quadratique;
6. chaque clip sélectionne le niveau le moins coûteux qui possède encore au moins autant de colonnes que sa largeur rendue;
7. le SVG dessine un corps RMS dense, une crête min/max fine et deux axes zéro stéréo, ce qui rend les attaques courtes plus lisibles dans une piste fortement compressée;
8. ce cache visuel demeure reproductible, absent du transport et du chemin DSP temps réel.

Le zoom de timeline est également rendu atomique. Chaque cran de molette multiplie la dernière valeur effective par son facteur; plusieurs événements rapides ne peuvent plus repartir d'une valeur périmée. Les unités pixel, ligne et page sont normalisées et bornées. La largeur et la position de layout du contenu sont calculées avec le même `pixelsPerBeat`; aucune écriture de `scrollLeft` ni transformation composite ne participe au zoom.

### Jalon 0.0.14 — Carte de tempo progressive

Le quatorzième flux vertical remplace le BPM maître constant par une unique carte de tempo partagée :

1. le BPM saisi ou produit par Tap Tempo crée le point de départ virtuel à `beat = 0`;
2. chaque clip analysé crée automatiquement une cible à son ancre turquoise, égale à son BPM source effectif;
3. les points sont triés par position musicale; si plusieurs clips partagent exactement une ancre, le clip ajouté le plus récemment devient l'autorité à cet endroit;
4. le BPM progresse vers la cible suivante par **paliers d'un temps** — la rampe est échantillonnée au début de chaque temps entier et tient jusqu'au suivant —, puis demeure constant après la dernière cible;
5. la conversion beat vers secondes intègre exactement `60 / BPM(beat)`; sa fonction inverse retrouve le beat depuis le temps audio avec l'inverse exponentielle du même segment;
6. le transport, le Seek, le playhead et les trois pistes utilisent cette même paire de conversions, ce qui empêche des horloges indépendantes de diverger;
7. le moteur de time-stretch recalcule la position source cible à chaque hop depuis la carte de tempo, puis le WSOLA aligne le raccord sur la waveform locale tout en convergeant vers cette autorité temporelle;
8. un ajout ou déplacement pendant Play capture le beat courant dans l'ancienne carte, construit la nouvelle courbe, puis reprend ce même beat dans la nouvelle carte sans rendu intermédiaire;
9. la règle affiche la rampe turquoise, ses cibles et leur BPM; le déplacement provisoire d'un clip déplace aussi sa cible avant la sauvegarde;
10. les cibles sont dérivées de `project_bpm`, `anchor_beat` et du BPM effectif des morceaux : aucune donnée créative dupliquée ni migration SQLite n'est nécessaire.

Le calcul coûteux beat↔temps n'est pas exécuté à chaque échantillon. Une occurrence mémorise les positions sources du hop courant et du précédent; la courbe n'est donc consultée qu'au changement de hop, tandis que l'interpolation PCM stéréo reste locale à la petite fenêtre de décodage existante.

### Jalon 0.0.15 — VU-mètre master stéréo

Le quinzième flux vertical introduit la première composante visuelle « studio vintage » sans séparer l'affichage du vrai moteur audio :

1. le point de mesure initial, en amont du limiteur, a été déplacé en sortie d’écoute (voir « Mesure du master »);
2. les canaux gauche et droit conservent chacun une enveloppe indépendante fondée sur la valeur absolue du signal;
3. le crête-mètre actuel a une attaque instantanée et une constante de retombée de 850 ms;
4. le moteur publie les enveloppes toutes les 128 frames, soit environ 2,9 ms à 44,1 kHz, dans deux atomiques float32 partagées avec la source actuellement placée dans Rodio;
5. la commande de transport déjà interrogée toutes les 50 ms transporte aussi les deux niveaux : aucun nouveau polling IPC n'est créé;
6. Pause, Seek, changement de source et fin de timeline remettent les valeurs à zéro; un compteur de génération force également la source audio suspendue à réinitialiser ses enveloppes lors de la reprise;
7. les 24 segments couvrent aujourd’hui −40 à 0 dBFS à raison de 1,67 dB par segment. La dernière LED peut s’allumer au plafond de 0,98 sans que le signal ait été écrêté;
8. deux rangées de LED montrent les niveaux L/R; les voyants distincts `GR` et `OL` indiquent la réduction et le dépassement résiduel;
9. le meter est strictement en lecture seule : il n'applique aucun gain, aucune normalisation et aucun traitement au signal observé;

Les LED du VU changent d'état directement et sans ombre portée dynamique. La lecture les actualise fréquemment; `box-shadow` ne peut pas être composé par Chromium et une trace le signalait encore comme animation à chaque changement de diode, même après retrait de la transition explicite. La couleur et le relief de la lentille suffisent à lire le niveau, sans transformer le VU en source continue de peinture et de layerisation.
10. aucune dépendance, donnée persistée ou migration SQLite n'est ajoutée.

Le style crème, bois sombre, laiton et aiguille rouge sert de prototype au futur langage visuel. Le reste de l'interface demeure inchangé afin d'évaluer ce choix avant de propager une esthétique vintage aux transports, contrôles et panneaux.

La Preview demeure un chemin d'écoute de repérage séparé et ne pilote pas le VU master de la timeline. Un éventuel meter de cue devra être présenté comme tel afin de ne pas confondre pré-écoute et sortie du mix.

### Jalon 0.0.16 — automation de volume et surcharge master

Le seizième flux vertical introduit une automation de gain non destructive sur chacune des pistes A, B et C :

1. un Volume Node contient un identifiant, une piste, une position en beats et un gain de `−∞` à `+12 dB`;
2. les positions sont calées au quart de beat et les points d'une même piste sont ordonnés dans le temps;
3. avant le premier point et après le dernier, le gain du point terminal est maintenu; sans point, la piste reste à `0 dB`;
4. entre deux points, l'interpolation est linéaire dans le domaine des décibels, puis convertie en amplitude par `10^(dB/20)`;
5. `−∞` est persisté par `NULL` ; deux bornes à `−∞` coupent tout le segment, et `−60 dB` ne sert de borne de calcul que si une seule extrémité est à `−∞`;
6. le gain est calculé séparément pour A/B/C après le time-stretch et avant la sommation master float32;
7. le mélange interne n'est plus abaissé automatiquement selon le nombre de clips superposés : le niveau de la timeline correspond donc au niveau nominal de la Preview à gain unitaire;
8. le VU observe le master avant sa borne de sortie, tandis qu'un état `OL` atomique s'allume dès que la valeur absolue non écrêtée dépasse la borne physique de `0,98` et conserve une brève rémanence visuelle;
9. la sortie physique demeure bornée à `0,98`; cette protection n'empêche ni le calcul float32 au-dessus de 0 dBFS ni le diagnostic fidèle d'une surcharge;
10. une édition pendant Play reconstruit seulement le plan d'automation compact et reprend au même beat, selon le mécanisme de rafraîchissement temps réel existant.

Le schéma SQLite 11 ajoute `timeline_volume_nodes` avec unicité de `(lane, beat)`. Les automations font partie des données créatives du projet, contrairement aux waveforms reproductibles. La signature du plan audio inclut tous les points afin qu'un changement de gain invalide correctement la source mise en file.

Le zoom à la molette utilise un écouteur DOM non passif unique. React publie simultanément la nouvelle largeur du contenu et sa position horizontale autour du playhead. Le suivi du transport emploie la même propriété de layout `left`; `scrollLeft` ne sert plus d'horloge visuelle et reste à zéro.

### Jalon 0.0.17 — time-stretch WSOLA et fréquence native

Le dix-septième flux vertical remplace le prototype de raccord granulaire dont les segments étaient fondus sans tenir compte de leur phase. Cette mécanique produisait un filtrage en peigne cyclique audible comme un trémolo ou une granulation, même lorsque le bus restait très loin de la saturation.

1. la position source nominale de chaque hop de 512 frames demeure dérivée de la carte globale de tempo; elle reste donc l'autorité de synchronisation et ne peut pas dériver librement;
2. la continuation naturelle du hop précédent sert de référence, et une recherche de corrélation normalisée examine une région bornée autour de la position nominale suivante;
3. la largeur de recherche dépend de la correction temporelle requise et demeure plus petite que celle-ci; le raccord gagne en cohérence de phase sans annuler progressivement le time-stretch demandé;
4. une seule position corrélée est choisie à partir de la somme mono d'analyse et appliquée aux deux canaux, ce qui préserve la phase stéréo;
5. le recouvrement utilise un fondu cosinus dont les gains sont complémentaires; les bords ont une pente nulle et ne créent plus les marches d'amplitude du fondu linéaire;
6. les positions fractionnaires sont lues par interpolation cubique à quatre points, plus fidèle dans le haut du spectre que l'interpolation linéaire précédente;
7. la fenêtre `VecDeque` réserve sa capacité de travail dès l'ouverture du clip; la recherche utilise des tableaux de pile fixes et n'alloue pas à chaque hop;
8. le moteur demande la fréquence d'échantillonnage réelle au périphérique Rodio/CPAL et construit la timeline à cette fréquence; une sortie Windows à 48 kHz ne reçoit donc plus une source artificiellement déclarée à 44,1 kHz;
9. les conversions secondes↔frames, la durée, le Seek et les constantes de temps du VU utilisent tous cette même fréquence réelle;
10. le décodage et tout le chemin DSP restent en float32. Un échantillon PCM 16 bits est représentable exactement en float32; cette conversion n'est ni une modulation, ni une source de granulation.
11. en suivi détaillé, la timeline reçoit une demi-fenêtre virtuelle de chaque côté. Une translation horizontale garde la lecture centrée jusqu’aux extrémités. En vue d’ensemble, seul le trait se déplace sur le mix fixe ;
12. le gain de repos d'une piste sans automation est `DEFAULT_TRACK_GAIN_DB`, une constante unique que lisent le moteur float32, le node posé automatiquement et la ligne affichée. Elle valait `−6 dB` — la réserve classique pour deux platines, puisque deux morceaux beatmatchés ont leurs kicks en phase et s'additionnent de +6 dB dans le pire cas. Ce chiffre datait d'une sortie bornée en dur, où tout dépassement s'entendait; le limiteur occupant désormais cette place et travaillant par défaut, elle passe à `−4 dB`. Le moteur en tenait autrefois sa propre copie en dur, que changer la première aurait laissée derrière;
13. l'insertion d'un clip écrit deux Volume Nodes persistants à cette même valeur, calés au début et à la fin visuels de son audio. Une node déjà présente exactement à cette position reste l'autorité et n'est jamais écrasée;
14. un déplacement de clip sélectionne les nodes de son ancienne piste dont la position appartient à son intervalle audio, puis les translate du même nombre de beats et les place sur la nouvelle piste avec le clip;
15. les nodes hors de cet intervalle restent immobiles. Une collision avec une node externe à la destination annule l'opération plutôt que de supprimer silencieusement une automation existante.
16. l'import MP3 lit aussi les champs texte ID3 `TPE1` (artiste) et `TIT2` (titre), puis les enregistre avec l'entrée de bibliothèque; les variantes ID3v2.2, v2.3 et v2.4 sont prises en charge, avec repli ID3v1;
17. le schéma SQLite 12 ajoute `artist`, `title` et `id3_scanned`. Au premier démarrage après migration, les fichiers existants et accessibles sont relus une fois afin de compléter leurs tags sans réimportation; un fichier absent est laissé à analyser lorsqu'il redevient disponible.
18. l'interface dérive l'état « IN USE » de la liste des clips du projet : une entrée de Library déjà référencée reçoit un repère visuel, sans être désactivée, car le doublage intentionnel d'un morceau doit rester possible.
19. le tri de Library reste une vue locale React, donc il ne modifie ni l'ordre stocké dans SQLite ni le projet. Il peut ordonner les entrées par artiste, titre, BPM ou état « IN USE »; un second clic inverse la direction, et les valeurs absentes restent après les valeurs connues.
20. un clic droit sur une entrée de Library propose `Remove Track`. La commande est désactivée tant qu'un clip du morceau est présent dans la timeline. Elle ne supprime jamais le fichier audio.
21. l'état « IN USE » est volontairement porté uniquement par l'overlay de la ligne, dans une teinte bleu-gris à faible opacité distincte des commandes d'ajout. Le BPM est présenté près du titre et Preview occupe la cellule de droite; une correction manuelle est signalée par un encadré crème, sans texte ni score de confiance.
22. Preview et l'éditeur Beatgrid utilisent une unique sortie Rodio, distincte du moteur de timeline. Les MP3 sont lus à leur taux d'échantillonnage déclaré puis convertis au taux du périphérique par le mixer; le VBR influe sur l'indexation et le Seek, pas sur la hauteur. La sortie Preview demande un tampon de 4 096 frames afin de privilégier une lecture stable pendant le décodage continu; si ce format n'est pas accepté par le périphérique, l'ouverture standard Rodio est conservée comme repli.
23. un clic de positionnement dans la timeline alors qu'une Preview est chargée est une bascule explicite vers la timeline : il enregistre d'abord le nouveau beat, libère la sortie Preview puis prépare et démarre le moteur timeline à cette position. Un cache timeline sans sortie active n'est jamais Seeké directement; il sera recréé par cette préparation.
24. `R` et `T` utilisent la même primitive de zoom que la molette, respectivement avec un delta de zoom arrière et avant équivalent à 120 px. La primitive conserve l'ancrage au playhead et son suivi centré pendant Play; ces raccourcis sont ignorés dans les champs texte et lorsqu'un modificateur système est enfoncé.
25. les nœuds BPM turquoise représentent des cibles de tempo persistantes, attachées chacune à un clip par `tempo_anchor_beat`, mais distinctes de l'ancre audio `anchor_beat`. Leur glisser-déposer ne déplace donc jamais le clip ni son automation; il recale seulement la cible sur une mesure complète, entre le début et la fin visuels du clip associé. Lorsqu'un clip est lui-même déplacé, sa cible est translatée du même delta afin de conserver leur relation.

Toute la bande verticale du ruler BPM constitue une zone de prise SVG invisible : un drag y sélectionne la cible BPM de clip la plus proche, sans seuil horizontal à deviner. Son identité React dépend uniquement du clip, jamais de sa position provisoire, afin que la capture de souris demeure active pendant un déplacement sur plusieurs mesures.

Les commandes Mute et Solo ne réservent plus une colonne de piste : deux boutons ronds M/S flottent au bord gauche de chaque voie, dans un calque non défilant au-dessus de la timeline. Elles restent donc accessibles à tout niveau de zoom sans réduire la largeur musicale disponible; seul le bouton lui-même intercepte le pointeur.

À l'ouverture du Beatgrid Editor, l'application charge automatiquement le MP3 sélectionné dans l'unique moteur Preview, le remet à zéro et le laisse en pause. Cette préparation réutilise la même bascule sûre Preview↔timeline que les autres previews : la sortie timeline est suspendue avant de réserver la sortie Preview, mais aucun son ne démarre avant l'action Play de l'utilisateur.

### Jalon 0.0.19 — Smart Filter bipolaire

Le premier jalon Smart Filter ajoute une sous-piste visible sous chaque voie audio. Elle est bipolaire : sa ligne médiane représente `0.0` et le bypass exact, la moitié haute le passe-haut et la moitié basse le passe-bas. Son interaction principale est un Filter Brush sans node visible : le beat où le drag commence devient exactement le début d'une bulle lissée, avec un retour automatique au bypass à sa fin. La bulle dure deux mesures par défaut; le déplacement horizontal pendant le geste règle sa largeur de 2 à 4 096 beats, soit 1 024 mesures — environ une demi-heure à 128 BPM. Un balayage long se dessine donc en une fois, après un zoom arrière suffisant pour que le geste couvre la durée voulue. Un geste sur une bulle existante fait l'une de deux choses selon l'endroit saisi. Près d'un de ses bords — à moins de huit pixels, une distance à l'écran plutôt qu'en beats, afin que la cible garde la même taille à tous les niveaux de zoom — le geste allonge ou raccourcit la courbe : le bord opposé reste immobile, l'intensité et la forme sont conservées, et le bord déplacé se cale sur la même grille du quart de beat que le reste du pinceau. Ailleurs dans la bulle, le geste modifie son intensité verticalement sans déplacer ni remplacer sa durée. Un redimensionnement s'arrête à la courbe voisine plutôt que de l'écraser, et ne peut ni s'inverser ni sortir des bornes de largeur.

Un redimensionnement nomme la plage qu'il remplace afin que l'ancienne étendue et la nouvelle soient écrites dans la même transaction : sans cela, une courbe raccourcie laisserait derrière elle son ancienne queue, et une courbe effacée avant d'être réécrite s'entendrait s'ouvrir en pleine lecture. Les valeurs situées à `±5 %` de la ligne centrale sont aimantées à zéro. La bande de fréquences complète reste volontairement discrète, tandis qu'une bulle dessinée devient bleu profond en passe-haut ou rouge profond en passe-bas; son contour crème lumineux conserve le highlight de l'action active.

L'espacement des échantillons persistés s'adapte à la longueur du geste : un quart de beat jusqu'à 512 échantillons, puis un pas plus large qui conserve ce plafond. Une courbe d'une demi-heure ne coûte donc ni plus de stockage, ni plus d'IPC, ni plus de hachage de signature qu'une courbe de deux mesures. Le pas demeure un multiple du quart de beat, afin que chaque échantillon tombe là où `validate_volume_beat` l'aurait calé et que la plage effacée lors d'un redessin ou d'une suppression les couvre tous. L'élargissement n'a pas d'effet audible : le moteur interpole entre les échantillons et lisse la coupure sur 8 ms, et un balayage aussi long progresse lentement.

Les échantillons internes du pinceau sont persistés dans `timeline_filter_nodes` avec la piste, le beat, la valeur normalisée `−1.0…+1.0` et une tension réservée pour la compatibilité des anciens projets. Ils appartiennent à la lane globale et ne suivent pas les clips lorsqu'ils sont déplacés. Leur écriture remplace atomiquement la zone de la bulle et ajoute des points de bypass à ses bornes : une transaction unique garantit que le DSP ne peut jamais lire un geste partiellement dessiné. La distance entre le bord d'une bulle et son point de bypass est une constante partagée : `FILTER_BUBBLE_BYPASS_EPSILON_BEATS` existe des deux côtés, dans `src/lib/filterShape.ts` et dans `src-tauri/src/timeline.rs`, afin que la courbe dessinée soit exactement celle qui est persistée.

Les trois paires voie audio / sous-piste Filter sont géométriquement identiques. Le bandeau séparateur de 6 px entre deux paires appartient au bord bas de la voie audio supérieure, et non au sommet de la bande de filtre inférieure : placé là, il empiétait sur les courbes qu'il surplombait, et un passe-haut complet venait buter dedans. Le bord bas d'une voie audio est en revanche toujours vide, un clip s'arrêtant 14 px avant et la ligne de volume n'y descendant jamais. La dernière piste ne l'affiche pas, n'ayant rien après elle dont la séparer.

Ce bandeau ne doit jamais être compensé en agrandissant une voie : une compensation en pourcentage ne peut pas suivre une hauteur en pixels fixes, et l'écart varierait alors avec la taille de la fenêtre. La ligne de bypass tombe au milieu exact de la bande, position que `filterNodeY` reproduit dans le SVG d'automation à partir de la même fraction.

Les clips et leurs waveforms forment un module visuel distinct du panneau vintage : surfaces gris anthracite légèrement éclaircies, fond waveform noir/gris, crêtes blanc cassé, corps RMS gris et axes neutres. Ils n'emploient aucun brun afin de préserver la lecture précise des transitoires sans devenir illisibles dans un panneau trop sombre.

Les clics droits Volume sont résolus au niveau du conteneur des trois paires de pistes, plutôt qu'au niveau d'une voie audio individuelle. La coordonnée verticale est ainsi toujours convertie contre la hauteur complète A/B/C, y compris lorsque le clic cible un clip superposé; un contrôle de Volume Node ou une sous-piste Filter bloque explicitement cette propagation.

Le moteur applique le filtre après le time-stretch, avant l'automation de volume et avant la sommation master. Ce jalon utilise un biquad Butterworth à Q fixe (`0,707`) : la valeur positive pilote un passe-haut de 50 Hz à 12 kHz, la valeur négative un passe-bas de 18 kHz à 90 Hz. Ces bornes évitent des extrêmes peu musicaux. Un mix sec/filtré maintient le bypass exact; un gain de compensation est appliqué ensuite. Le passe-haut suit une rampe linéaire en dB de 0 à +4,5 : ce qu'il retire s'entend partir, et ce qui reste est aigu, donc léger en crête. Le passe-bas suivait la même rampe jusqu'à +6 dB. La mesure la dément. En sonie pondérée K, fermer le passe-bas jusqu'à 260 Hz sur un morceau de dance ne coûte que 0,4 dB — le grave portait déjà l'essentiel de l'énergie — pendant que le rattrapage ajoutait 4,8 dB de crête. Ces décibels n'apportaient rien à l'oreille et poussaient un grave déjà à pleine échelle contre le limiteur, qui sur une onde à 55 Hz suit le cycle et déforme au lieu de retenir. Le passe-bas suit donc une bosse, `2,0 × sin²(π·course) + 0,8 × course` : un sommet de 2,4 dB à mi-balayage, là où le retrait du médium s'entend, puis un retour à 0,8 dB à la fermeture, où il ne reste qu'un grave que l'oreille compte à peine et que la crête compte pleinement. La valeur audio est lissée sur 8 ms pour éviter un pop lors d'une automation abrupte ou d'un passage de LP à HP. La tension du node de départ d'un segment est persistante et s'édite avec `Shift + molette` sur ce segment. React échantonne la courbe de puissance et Rust applique exactement la même fonction : `progress ^ (2 ^ (tension × 2))`. La courbe dessinée est donc celle entendue, sans segments droits d'automation.

La courbe globale reste définie en BPM dans l'espace des beats — l'axe musical de la timeline —, mais elle est **échantillonnée par temps** et non évaluée en continu : voir « Le tempo change sur les temps » plus bas. Toute autre définition de la courbe devra modifier ensemble `bpm_at_beat`, `seconds_at_beat`, leur inverse et le tracé React; elle ne doit jamais être simulée dans le seul time-stretcher.

Le WSOLA réduit fortement les artéfacts du prototype pour les écarts de tempo usuels d'un mix DJ. L'architecture conserve néanmoins le moteur derrière sa frontière interne : si les essais musicaux montrent que les ratios extrêmes ou les sources harmoniques soutenues exigent un phase-vocoder à verrouillage de phase et gestion des transitoires, ce remplacement ne devra toucher ni la carte de tempo, ni le projet SQLite, ni l'interface.

### Après 0.0.19 — dynamique master, sidechain, rognage et renommage

Ce bloc n'est pas numéroté : la numérotation des jalons avait divergé de la version du paquet, et tout ce qui suit a été livré dans la **1.0.0**.

La **chaîne master** est complète et commutable depuis deux boutons. `LIMIT` engage un limiteur stéréo-lié à la place de l'écrêtage brut. `COMP` engage un compresseur de collage à caractère fixe, sa teinte de console et sa saturation. Le détail de chaque module — seuils, constantes de temps, ordre et raisons — est décrit dans « Effets internes modulaires ». Le **sidechain** n'a pas d'interrupteur : un clip porte la clé ou ne la porte pas, ce qui est déjà la commande.

Le **rognage de clip** est décrit dans « Timeline et clips ». Il réutilise les colonnes que la scission avait introduites, sans nouveau schéma.

Trois **raccourcis** agissent sur une piste armée au pointeur : `B` scinde, `Shift+S` bascule le solo, `Shift+M` le mute. Shift est le modificateur de piste, ce qui laisse les lettres libres à la frappe; `Ctrl+S` et `Ctrl+M` sont rendus au système. Trois autres reprennent le rail d'affichage sans modificateur — `E` pour `VIEW`, `S` pour la forme du crayon, `D` pour sa période —, et suivent les mêmes conditions que les boutons : ce qui est grisé à la souris ne s'arme pas au clavier.

Le programme s'est appelé **EZ-DJ**, puis **BeatForge**. L'identifiant de paquet passant de `ca.ezdj.app` à `ca.beatforge.app`, puis à `ca.mixcanvas.app`, et Tauri en déduisant le dossier de données, une installation existante aurait démarré comme si sa bibliothèque avait disparu. `adopt_legacy_library` reprend au premier lancement la base laissée sous l'ancien identifiant, journal d'écriture anticipée compris — la base est copiée en dernier, car c'est elle que teste la garde, de sorte qu'une copie interrompue se refait au lancement suivant au lieu d'exposer une base privée de son journal.

L'interface est **unilingue anglaise**. Cinquante-huit messages d'erreur y sont passés en une fois. Un balayage par accents ne suffit pas à les trouver toutes — « Ce clip n'existe plus dans la timeline » n'en contient aucun; il faut chercher des mots-outils français, dont deux dans une même chaîne ne peuvent pas être de l'anglais.


### Après le renommage — fichier de projet, bounce, panoramique et crayon

Le **fichier de projet** `.mixcanvas` sort le travail de la base : un JSON qui porte la bibliothèque entière, les corrections de beatgrid, la carte de tempo et toute la timeline. Le cache d'analyse y est inclus plutôt que référencé, faute de quoi ouvrir un projet sur une machine neuve imposerait de tout réanalyser avant de voir quoi que ce soit. Charger **remplace** la bibliothèque au lieu de s'y ajouter : mélanger deux sessions donnait une bibliothèque qui n'appartenait à aucun des deux projets. Les champs ajoutés après coup — le panoramique, par exemple — sont lus avec `#[serde(default)]`, de sorte qu'un projet plus ancien s'ouvre encore.

Le **bounce** rend la timeline hors ligne, en 16 bits / 44,1 kHz stéréo entrelacé. Il traverse exactement la même chaîne que la lecture, chaîne master comprise, avec l'état des boutons `COMP` et `LIMIT` au moment du rendu : un fichier qui ne sonnerait pas comme ce qu'on vient d'entendre n'aurait aucun intérêt. Il n'est pas temps réel et prend le temps qu'il faut. Le silence de tête est sauté — un mix qui commence à la mesure 9 ne doit pas livrer huit mesures de rien —, la conversion en entier passe par un **dither TPDF**, et l'en-tête RIFF est réécrit à la fin quand la taille est connue. Une fenêtre de progression suit le rendu, qui tourne sur `spawn_blocking` pour ne pas geler l'interface.

L'**automation de panoramique** double celle du volume : une ligne par piste, centrée par défaut, avec sa propre couleur et son propre pointillé. Nœud vers le haut, la piste part à gauche; vers le bas, à droite. La loi est à **puissance constante** — √2/2 sur chaque côté au centre —, sans quoi le centre paraîtrait plus fort que les extrêmes et un balayage s'entendrait comme une bosse. Un clip déposé pose ses **deux ancres au centre** aux bouts de sa durée visible, comme il pose celles de volume : sans elles, une automation écrite plus loin sur la voie remonterait jusqu'à son début, la ligne rampant entre ses nœuds. Comme celle de volume, elle **suit le clip qui la contient** quand il se déplace, sur la même voie ou sur une autre : les deux tables passent par la même fonction, désignée par leur nom, faute de quoi l'une des deux finirait par cesser de suivre en silence. Ce qui est hors du clip ne bouge pas. Le bouton `VIEW` fait défiler ce qui est montré : panoramique, volume, les deux, rien. C'est un réglage d'affichage, donc local à la vue et non persisté : rien de ce que le moteur rend n'en dépend.

La bande de filtre garde son propre geste, séparé du crayon d'automation : `Ctrl` enfoncé, elle se dessine **à main levée**, la valeur pointée peinte sur chaque quart de temps parcouru. Sans `Ctrl`, le pinceau à bulle et sa pente. Une enveloppe préétablie décrit mal un balayage qu'on entend avant de savoir le nommer, et le filtre est la seule ligne toujours affichée : elle mérite son geste plutôt qu'un partage avec les autres.

Le **crayon** dessine une forme préétablie d'un seul glissé — carré, sinus, triangle, sur ½, 1, 2 ou 4 temps —, l'étendue et la hauteur du geste donnant la longueur et l'amplitude. Armé, c'est un **mode** : le déplacement de clip est suspendu et le curseur devient un crayon, sans quoi tout trait commencé sur de l'audio partirait en déplacement. Il ne peut pas s'armer sans ligne affichée, et se désarme si `VIEW` les masque toutes : dessiner sur ce qu'on ne voit pas revient à écrire dans le vide. La courbe s'écrit pendant le geste, par les mêmes fonctions que l'écriture définitive. Chaque trait est **ancré au repos à ses deux bouts** — le centre en panoramique, le niveau en place en volume — pour ne pas créer d'automation *vers* le dessin; l'ancrage est posé et non déduit, puisque selon la forme le premier point tombe sur une crête ou sur un creux. La géométrie vit dans `src/lib/automationShapes.ts`, testée seule, et le serveur revalide le plafond de nœuds qu'elle respecte déjà.

Le **sidechain lit le clip-clé tel qu'il arrive dans le mix** : son enveloppe de volume et sa place dans le champ stéréo, et non son signal brut. Baisser la clé allège le pompage, ce qui permet d'en écrire une progression; la pousser sur un côté l'allège aussi de trois décibels au maximum, comme une console dont le départ est pris après le panoramique. Les deux passent par la profondeur du ducking et non par le niveau du détecteur, dont le déclenchement compare deux énergies et ignore donc le niveau qu'on lui donne. Enfin, la **correction de beatgrid** se fait en deux temps : `Tap 1` ajuste une grille à plusieurs premiers temps choisis musicalement, puis `Snap to beat` laisse l'audio en raffiner la période sans remplacer ce choix de phase.


### Séparation en stems

Un clip porte deux touches, `VOX` et `MUS`, à gauche de la chaîne du sidechain. Trois états pour deux touches : rien d'allumé, le morceau entier. Le premier clic lance un rendu hors ligne avec la fenêtre de progression du bounce; les suivants sont instantanés.

**Seule la fenêtre que le clip fait entendre est séparée**, marge de quatre secondes comprise. Séparer un morceau entier pour huit mesures utilisées coûterait vingt fois le travail nécessaire, ce qui est insoutenable sur une longue timeline. La marge donne au modèle le contexte dont il a besoin pour décider, et laisse de quoi repousser un rognage de quelques mesures sans retomber dans le silence.

La difficulté est la géométrie : un clip calcule sa position depuis le fichier source, et un stem qui ne couvre qu'une fenêtre ne commence pas au même endroit. Le stem retient donc l'instant de la source où il commence, et le plan de rendu recule le premier temps d'autant — le clip ne bouge pas en basculant. C'est ce qui rend la fonction utilisable en mix : l'acapella d'un morceau se dépose sur l'instrumental d'un autre en étant déjà calée.

Le modèle est **open-unmix**, licence MIT, 18 Mo en demi-précision. Il reçoit un spectrogramme d'amplitude et rend un masque : la transformée de Fourier vit dans `src-tauri/src/audio/stems.rs`, jamais dans le graphe. Ce n'était pas un choix mais une contrainte — la branche spectrale de Demucs, meilleure à l'oreille, est bâtie sur des nombres complexes qu'ONNX ne sait pas représenter, et trois tentatives d'export l'ont confirmé. Seule la cible « voix » est apprise; l'instrumental est `mix − voix` dans le domaine temporel, ce qui divise le modèle par deux et garantit que les deux stems se resomment exactement en l'original.

Le travail se fait **par tranches de 256 trames** : un spectrogramme entier pèserait deux cents mégaoctets par canal. Un test vérifie que le découpage rend le même signal qu'un traitement d'un bloc, faute de quoi le raccord s'entendrait toutes les six secondes.

Les sources doivent être à **44,1 kHz** : un spectre analysé ailleurs range les mêmes sons dans d'autres bandes, et le modèle chercherait une voix là où il n'y en a pas.

## Composants du système

### 1. Bibliothèque musicale

La bibliothèque indexe les fichiers sans les dupliquer. Pour chaque fichier, elle conserve au minimum :

- chemin du fichier;
- titre et artiste lorsqu'ils sont disponibles;
- durée;
- BPM analysé et BPM corrigé, s'il y a lieu;
- beatgrid et position du premier temps;
- état de l'analyse;
- données simplifiées nécessaires à l'affichage de la forme d'onde.

Un fichier déplacé ou manquant doit être signalé et pouvoir être relié à son nouvel emplacement.

Le schéma SQLite conserve l'identifiant interne, le chemin original, une clé de chemin normalisée, le nom de fichier, l'artiste et le titre ID3 optionnels, la durée, la fréquence d'échantillonnage, le nombre de canaux, le BPM, la confiance, le premier beat, le nombre de beats, l'état de l'analyse, une erreur éventuelle et la date d'ajout. La table `track_beats` conserve chaque position en millisecondes avec une clé étrangère vers le morceau. Le schéma 5 ajoute `track_waveforms`, initialement composée de quatre blocs min/max stéréo. Le schéma 6 élargit la contrainte de `timeline_clips.lane` de la seule piste 0 aux pistes 0 à 2. Le schéma 7 ajoute `timeline_lanes` et ses états booléens Mute/Solo pour les trois pistes. Le schéma 8 ne crée aucune nouvelle colonne : il constitue une migration de données qui recale les anciennes ancres sur les mesures 4/4. Le schéma 9 ajoute la version du cache d'analyse. Le schéma 10 remplace les anciennes waveforms par six blocs min/max/RMS stéréo haute définition avec suppression en cascade. Le schéma 11 ajoute les Volume Nodes persistants des trois pistes. Le schéma 12 ajoute `artist`, `title` et le marqueur `id3_scanned` pour le rattrapage sûr des entrées existantes. Le schéma 13 ajoute `timeline_clips.tempo_anchor_beat`, initialisé à l'ancienne ancre de chaque clip afin de séparer la cible BPM de sa position audio. Le schéma 14 ajoute `timeline_filter_nodes` et ses valeurs bipolaires de filtre par lane. Le schéma 15 ajoute `timeline_clips.eq_settings`, l'égaliseur par clip sérialisé en JSON. Le schéma 16 ajoute `timeline_clips.trim_start_beats` et `trim_end_beats`, qui permettent à deux sous-clips issus d'une scission de référencer le même MP3 sans le dupliquer. Le schéma 17 ajoute `project_settings.limiter_enabled`. Le schéma 18 ajoute `project_settings.compressor_enabled`. Le schéma 19 ajoute `timeline_clips.is_sidechain_key`. Le schéma 20 supprime `project_settings.ducking_enabled`, que le schéma 19 avait introduit avant que l'interrupteur global ne se révèle redondant : les migrations forment un journal, on n'en réécrit pas les entrées passées. Le schéma 21 ajoute l'automation de panoramique par piste. Le schéma 22 introduit d'abord des stems rattachés au morceau et le sélecteur de stem du clip. Le schéma 23 remplace cette première géométrie par `clip_stems`, car seule la fenêtre réellement utilisée par chaque clip est séparée; `source_from_ms` conserve son origine dans le fichier. Le schéma 24 ajoute aux stems leurs six blocs de waveform stéréo min/max/RMS. Le schéma 25 ajoute `clip_bakes`, la cuisson d'un clip : le fichier rendu, son origine dans la source, ses six blocs de waveform, et surtout la colonne `removed`, qui conserve telle quelle l'automation retirée au moment de la cuisson. C'est elle qui rend l'opération réversible; sans elle, cuire un effet serait un aller simple, et un bouton sans retour finit par ne plus être cliqué. Le schéma 26 ajoute `timeline_draw_groups` et rattache les points de Volume/Pan générés par un geste Draw avec `draw_group_id`; le moteur conserve ainsi tous les échantillons audio tandis que l'interface peut représenter et supprimer le geste comme une seule courbe. Le schéma 27 ajoute `timeline_clips.tempo_target_bpm`, nullable : le tempo que la courbe globale vise à l'ancre de ce clip. `NULL` veut dire « la vitesse native du morceau », le cas ordinaire. Cette colonne sépare deux idées que le programme confondait — corriger une analyse fausse, qui appartient à la bibliothèque, et décider d'une vitesse de lecture, qui appartient au clip.

`CURRENT_DATABASE_SCHEMA` estampille toujours `LATEST_SCHEMA_VERSION`, car il est également rejoué après une migration afin de vérifier la présence des tables et des index. Une valeur périmée à cet endroit ramènerait la base à une version antérieure et rejouerait les dernières migrations à chaque démarrage. Les colonnes ajoutées par `ensure_column` portent les mêmes contraintes `CHECK` que le schéma neuf, afin qu'une base migrée et une base créée de zéro acceptent exactement les mêmes valeurs.

`PRAGMA user_version` versionne le schéma afin que les futures modifications puissent être migrées explicitement. Le jalon 0.0.3 migre automatiquement le schéma 1 vers le schéma 2; le jalon 0.0.4 migre ensuite le schéma 2 vers le schéma 3; le jalon 0.0.5 migre le schéma 3 vers le schéma 4; le jalon 0.0.7 migre le schéma 4 vers le schéma 5; le jalon 0.0.8 migre le schéma 5 vers le schéma 6; le jalon 0.0.9 migre le schéma 6 vers le schéma 7; le jalon 0.0.10 migre le schéma 7 vers le schéma 8; le jalon 0.0.11 migre le schéma 8 vers le schéma 9; le jalon 0.0.13 migre le schéma 9 vers le schéma 10; le jalon 0.0.16 migre le schéma 10 vers le schéma 11; le jalon 0.0.17 migre le schéma 11 vers le schéma 12; le jalon 0.0.18 migre le schéma 12 vers le schéma 13; le jalon 0.0.19 migre le schéma 13 vers le schéma 14, puis 14 vers 15 et 15 vers 16. Les schémas 17 et 18 ajoutent les interrupteurs `limiter_enabled` et `compressor_enabled`, le schéma 19 la colonne `is_sidechain_key`, et le schéma 20 retire `ducking_enabled`. Les schémas 21 à 25 ajoutent successivement le panoramique, les stems, leur portée par clip, leurs waveforms et la cuisson réversible d'un clip; le schéma 26 ajoute les groupes Draw persistants, le schéma 27 la cible de tempo propre à chaque clip, le schéma 28 la taille de la pièce de reverb, le schéma 29 les nœuds d'envoi de reverb par voie, le schéma 30 retire la taille de la pièce — elle ne changeait que la durée de la queue, et un seul réglage vaut mieux qu'un choix qui ne se fait pas —, le schéma 31 ajoute les nœuds d'envoi de flanger dans leur propre table, jumelle de celle de la reverb, le schéma 32 fait de même pour le bitcrush et le schéma 33 pour le delay — une table par effet joué, sans colonne discriminante : des tables jumelles se relisent, là où un discriminant oblige à vérifier partout qu'on a filtré sur le bon effet. Le schéma 34 ajoute `app_preferences`, une table clé-valeur pour les réglages qui appartiennent à la personne qui se sert du programme et non au mix — le tri de la bibliothèque en est le premier. Le schéma 38 ajoute `timeline_clips.ducks_under_key`, décrit plus haut. Le schéma 39 ajoute `clip_stems.from_bake` et fait passer la clef de `(clip, sorte)` à `(clip, sorte, origine)`, ce qu'aucun `ALTER` ne sait faire : `clip_stems` et `removed_clip_stems` sont donc reconstruites, et tout ce qui existait est marqué comme venant de la source. Le schéma 37 ajoute `removed_clip_stems` et `removed_clip_bakes`, l'attente décrite plus haut. Le schéma 35 ajoute `timeline_clips.muted` : couper un clip seul, là où le `MUTE` d'une voie emporte ses voisins. Le schéma 36 ajoute `looping`, `loop_lead_beats` et `loop_tail_beats` — l'état bouclable d'un clip et de combien sa boucle déborde du motif de part et d'autre; le motif lui-même reste décrit par le rognage, si bien qu'éteindre la boucle rend le clip exactement tel qu'il était. La seconde cloche du Clip EQ, elle, n'a demandé aucun schéma : `eq_settings` est du JSON, et trois champs de plus s'y ajoutent sans migration. Elle est volontairement opaque à Rust, qui range et rend des chaînes sans savoir ce qu'elles signifient : un réglage ajouté ne demande donc ni migration ni commande de plus. Les migrations peuvent être enchaînées depuis le schéma 1 et conservent les entrées, leurs analyses, leurs corrections, leurs clips, leurs états de piste et leurs automations. Seul le cache waveform reproductible est invalidé au passage vers le schéma 10.

Le schéma 40 ajoute la quatrième piste, D. Les dix tables dont la contrainte de piste était bornée à C sont reconstruites dans une transaction. Les clés étrangères sont suspendues avant cette transaction, vérifiées avant validation et réactivées après succès ou annulation, afin que le remplacement de `timeline_clips` conserve ses stems et ses bakes. Une base neuve et une base migrée acceptent ainsi les mêmes quatre pistes.

Le nombre de pistes appartient à `timelineLane.ts` côté interface et à `timeline.rs` côté moteur. La géométrie des automations et les tableaux audio en dérivent. Un seul conteneur vertical fait défiler voies, clips, automations, tête de lecture et commandes M/S; le transport et le navigateur horizontal restent visibles. La molette parcourt les pistes, Ctrl + molette zoome et Shift + molette déplace la vue dans le temps. Le format de projet passe à 2 pour que les anciennes versions refusent clairement les nouvelles sauvegardes; les fichiers de format 1 restent importables et réinitialisent D lorsqu’elle est absente.

Le jalon 0.0.2 signale les fichiers manquants et permet de retirer leur référence. La fonction de reliaison vers un nouvel emplacement demeure à ajouter lorsque le format de projet utilisera lui aussi ces identifiants.

### 2. Analyse audio

L'analyse s'exécute en arrière-plan afin de ne pas bloquer l'interface. Elle décode le MP3 pour produire les informations nécessaires sans conserver inutilement tout l'audio décodé en mémoire.

L'analyseur initial est un module Rust interne sans nouvelle dépendance DSP. Il travaille sur une représentation temporelle compacte et conserve une interface de résultat indépendante de l'algorithme. Pendant le même décodage, il calcule aussi les six enveloppes min/max/RMS nécessaires à l'affichage stéréo, sans conserver le PCM complet. Un autre moteur pourra ainsi remplacer l'estimation BPM si les tests sur une collection musicale représentative montrent que sa précision est insuffisante.

La version 0.1 cherche :

- le BPM source;
- les positions des beats;
- le premier temps de la mesure;
- la durée;
- les données de forme d'onde.

La version 0.1 peut supposer que le tempo interne d'un morceau est constant. Les morceaux live, les vieux enregistrements et les chansons comportant des variations de tempo nécessiteront ultérieurement une beatgrid source à plusieurs marqueurs.

Puisque l'analyse automatique peut se tromper, les corrections minimales suivantes sont disponibles depuis le jalon 0.0.4 :

- saisir un BPM manuellement;
- doubler ou diviser le BPM par deux;
- repositionner le premier beat ou le premier temps.

Les résultats automatiques et les corrections sont stockés séparément dans le schéma 3 afin que l'analyse originale puisse être restaurée.

### 3. Courbe de tempo

La courbe est composée de marqueurs placés à des positions musicales sur la timeline. Un marqueur contient au minimum une position et une valeur BPM. Depuis le jalon 0.0.14, le point de départ provient du BPM du projet et chaque ancre turquoise produit automatiquement une cible égale au BPM effectif de son clip.

Une cible est portée par `tempo_anchor_beat`, distinct de l'ancre audio `anchor_beat` depuis le jalon 0.0.18. Cette distinction impose une règle stricte : tous les chemins qui construisent une `TempoMap` doivent la dériver de la même fonction. Le moteur audio compare la signature de la carte mise en cache à celle que le transport lui présente; deux cartes bâties sur des colonnes différentes produisent des signatures différentes, le moteur rejette alors son propre cache et le Seek cesse silencieusement de fonctionner. `tempo_targets` et `project_end_beat` sont donc les seules sources de vérité, partagées par `project_timing`, `snapshot` et `render_plan`. La longueur du projet doit pour la même raison tenir compte du rognage des sous-clips, et non de la durée complète du fichier source.

Entre deux marqueurs, le moteur offre :

- un tempo constant;
- une progression linéaire du BPM courant vers le BPM du marqueur suivant.

Exemple : un marqueur à 124 BPM suivi huit mesures plus tard d'un marqueur à 128 BPM produit une accélération graduelle sur ces huit mesures. La grille du projet, le transport et les trois pistes audio utilisent tous la même courbe.

Les marqueurs de clips se calent sur leurs ancres de mesure. Les courbes libres, les formes d'accélération complexes, l'édition manuelle de cibles intermédiaires et les automations de tempo par clip sont reportées après la version 0.1.

### 4. Tap 1 multi-mesures

Le bouton Tap 1 ne demande pas des pulsations quelconques : chaque pression désigne le premier temps de la mesure suivante. La position est lue directement dans `preview_snapshot`, donc dans l'horloge source du moteur audio. Ni l'heure de l'événement navigateur, ni le rafraîchissement périodique du mini-player ne peuvent quantifier le geste à 50 ms ou confondre une latence d'interface avec le temps du MP3.

Quatre premiers temps consécutifs sont requis, huit sont recommandés et la série s'arrête à seize sans faire glisser son premier repère. Pour le tap d'indice `i`, MixCanvas connaît le beat `4i`. Une régression linéaire des positions source sur ces indices ajuste simultanément la durée d'une mesure et l'interception de la droite : la première donne `BPM = 240 000 / millisecondes_par_mesure`, la seconde raffine la position du premier temps. Toutes les pressions contribuent, plutôt que les deux extrémités seulement, ce qui répartit l'erreur humaine sur la durée observée. L'interface expose l'erreur quadratique moyenne en millisecondes comme retour de stabilité.

Une série dont un intervalle s'écarte de plus de 40 % de l'intervalle médian est refusée : une mesure oubliée vaut presque exactement deux intervalles et ne doit jamais être interprétée comme un ralentissement réel. Revenir en arrière dans la Preview démarre automatiquement une nouvelle série; `Clear` la retire explicitement et remet les champs à la correction enregistrée. Une saisie manuelle du BPM ou du premier temps retire aussi la série afin que l'interface ne présente pas comme mesuré un nombre qui vient d'être remplacé.

Tap 1 remplit directement le BPM et le premier temps, mais ne persiste rien. Dès quatre mesures cohérentes, `Snap to beat` peut utiliser ce BPM comme fenêtre de recherche étroite et recaler la phase choisie sur le beat audio le plus proche. `Save Correction` demeure l'unique confirmation qui écrit la correction.

Le mini-player du Beatgrid Editor offre `½ SPEED`. Il s'agit volontairement d'un varispeed Rodio à `0.5`, et non du time-stretch musical de la timeline : le pitch descend, mais les attaques restent franches pour être pointées à la main. Rodio exprime toutefois `Player::get_pos()` dans le temps transformé par le varispeed : à demi-vitesse, cette coordonnée avance deux fois plus loin que la position équivalente dans le MP3 source. `PreviewEngine` multiplie donc la position Rodio par la vitesse avant de la publier, et divise inversement toute cible de Seek par cette vitesse. Tap 1 reçoit ainsi des positions source et calcule le BPM natif — donc deux fois le BPM brut observé à demi-vitesse. Lors d'un changement de vitesse, le moteur capture d'abord la position source avec l'ancien facteur, puis se recale avec le nouveau afin d'éviter tout saut. La commande IPC n'accepte que `0.5` et `1.0`. Charger un autre morceau, céder la sortie à la timeline ou fermer l'éditeur remet la Preview à vitesse normale.

La rangée de correction ne contient plus `÷2` ni `×2`. Le bouton `Clear` reste en place et devient disponible dès qu’une première capture est en cours, avant même sa réponse. Tap 1 ne se déplace donc pas sous la souris. L’erreur RMS n’est affichée qu’une fois les quatre prises minimales obtenues ; son nombre seul devient vert lorsqu’elle est strictement inférieure à 20 ms.

### 5. Timeline et clips

La timeline contient trois pistes stéréo et une piste dédiée à la courbe de tempo. Un clip représente une région d'un fichier de la bibliothèque.

Un clip conserve conceptuellement :

- le fichier source;
- la piste de destination;
- sa position de départ sur la grille du projet;
- son point d'entrée dans la beatgrid source;
- sa longueur;
- ses réglages d'égalisation propres (**Clip EQ** : passe-haut, deux cloches paramétriques, passe-bas, gain) et ses fenêtres de découpage non destructif (**subclips**);
- ses éventuels paramètres de gain et d'automation de volume;
- les corrections de synchronisation qui lui sont propres.

Lorsqu'un clip est déplacé :
  - `src/components/TimelinePanel.tsx` : Vue principale de la timeline multipiste (pistes audio, grilles de tempo, enveloppes de volume et filtres dynamiques).
  - `src/components/ClipEqModal.tsx` : Fenêtre modale d'Égaliseur de morceau (Clip EQ 4 bandes + Trim Gain).
  - `src/components/HelpModal.tsx` : Fenêtre modale de guide des raccourcis clavier et contrôles d'utilisation en anglais.

Chaque clip dispose de sa propre chaîne d'égalisation paramétrique stéréo 3 bandes, entièrement traitée en temps réel par le moteur DSP Rust (`src-tauri/src/audio/timeline.rs`) :
- **Passe-Haut (HPF)** : Filtre Biquad passe-haut avec fréquence de coupure ajustable de 20 Hz à 20 000 Hz.
- **Égaliseur Bell Paramétrique (EQ3)** : Filtre Biquad peaking/notch permettant une atténuation progressive jusqu'à **-∞ dB** (coupure totale / notch) et une amplification jusqu'à **+6 dB**, avec un facteur de résonance Q ajustable de 0,1 à 10,0.
- **Passe-Bas (LPF)** : Filtre Biquad passe-bas avec fréquence de coupure ajustable de 20 Hz à 20 000 Hz.
- **Interface et lecture** : la fenêtre `ClipEqModal.tsx` et ses infobulles sont en anglais. Le graphique réagit immédiatement. L’envoi au moteur et à SQLite (colonne `eq_settings`, migration v15) est différé de 200 ms pendant le réglage ; fermer déclenche la validation sans ce délai.

#### Scission de Clip (Touche "B" / Subclips Autonomes & Anti-Chevauchement)
Appuyer sur la touche **"B"** scinde le clip de la **piste armée** au curseur de lecture. La piste est armée en pointant n'importe où dedans — bande de filtre, forme d'onde, ou l'espace entre les deux — et un repère rubis l'indique à côté de sa colonne M/S. Sans cette désignation, le raccourci prenait le premier clip du tableau enjambant le playhead, c'est-à-dire un clip arbitraire dès que plusieurs pistes jouent ensemble. `Shift+S` et `Shift+M` agissent sur la même piste armée. La scission produit :
- Le clip original est découpé de manière non destructive en deux subclips indépendants dans SQLite (migration v16 ajoutant `trim_start_beats` et `trim_end_beats`).
- Chaque subclip hérite de son propre identifiant, de son propre `ClipEqSettings`, de ses propres nœuds d'enveloppes de volume et peut être déplacé ou édité séparément sur n'importe quelle piste.
- **Affichage Précis des Waveforms** : Le composant `ClipWaveform.tsx` tronque le tableau de crêtes de forme d'onde (`leftMin`, `leftMax`, `leftRms`, etc.) exactement selon l'intervalle `[trimStartBeats, durationBeats]`. Les subclips n'affichent plus la forme d'onde entière étirée, mais uniquement leur section audio dédiée.
- **Moteur Anti-Chevauchement (Anti-Overlap)** : Le backend Rust (`clips_overlap` dans `src-tauri/src/timeline.rs`) interdit formellement toute superposition de deux clips ou subclips sur la même piste. Si un déplacement ou un ajout créerait un chevauchement (`start_a < end_b && end_a > start_b`), l'opération est refusée.
- Les migrations de la base de données utilisent la fonction résiliente `ensure_column` (inspectant `PRAGMA table_info`) afin de garantir l'idempotence des opérations de schéma et d'éviter tout conflit de nom de colonne existante (`duplicate column name`).

#### Rognage de clip (trim)

Approcher une extrémité de clip change le curseur en bracket — `[` au début, `]` à la fin — et le glissé masque ou redonne du matériel, calé sur le quart de temps. L'ancre ne bouge jamais : un rognage change ce qui est entendu du morceau, pas où le clip se trouve, de sorte que tout ce qui reste audible garde sa place sur la grille. C'est ce qui le distingue d'un déplacement.

Le rognage est stocké comme le nombre de temps masqués à chaque bout, dans les colonnes que la scission utilisait déjà. Il est donc réversible : ré-étirer est le même geste avec un nombre plus petit, jusqu'à zéro où le morceau entier revient. `set_clip_trim` revalide côté Rust ce que l'interface a déjà borné — un demi-temps de clip au minimum, et aucune croissance dans un voisin de la même piste.

La géométrie vivante du geste est calculée une seule fois, par `clipWithTrim`, et la boîte du clip comme la fenêtre de forme d'onde en descendent. Les séparer fait comprimer une tranche fixe d'échantillons dans une boîte qui rétrécit, ce qui se lit comme un time-stretch et non comme un rognage.

Le prototype expose les trois pistes, leurs états Mute/Solo et la rampe du tempo global. SQLite conserve `library_track_id`, `lane`, `anchor_beat`, `eq_settings`, `trim_start_beats` et `trim_end_beats`. La cible BPM est dérivée du morceau afin qu'une correction de beatgrid demeure l'unique autorité. La durée visuelle, le pré-roll et les extrémités du clip sont aussi des valeurs dérivées plutôt que des données dupliquées. Le clic d'ajout automatique part de la piste suivant le clip le plus récent, puis retient la première des trois qui soit réellement libre à cet endroit — la rotation ne fixe que l'ordre d'essai, car avancer d'une piste ne dit rien sur sa disponibilité. Le premier temps du nouveau clip se place sur la mesure la plus proche du playhead. L'erreur de chevauchement n'est renvoyée que si les trois pistes sont occupées. Un dépôt choisit plutôt sa piste et sa mesure sous le pointeur. Le dépôt et le déplacement restent disponibles pendant Play, et Rust remplace alors le plan audio compact au même beat musical.

### 6. Preview

Le Preview utilise un chemin d'écoute distinct de la timeline. Il lit le morceau à son tempo et à sa tonalité d'origine afin de permettre une audition fidèle avant de l'ajouter au projet.

Une seule preview peut jouer à la fois dans la version 0.1. Son indicateur compact n'est monté dans l'interface que lorsqu'un morceau a été chargé depuis la bibliothèque; il affiche le morceau, la progression et uniquement la commande Play/Pause. Depuis le jalon 0.0.6, démarrer une Preview met la timeline en pause et démarrer la timeline met la Preview en pause, ce qui évite deux périphériques concurrents audibles.

Une rangée de bibliothèque ne porte plus de flèche d'écoute. Cliquer le nom lance la même preview, et c'est le geste qu'on tente en premier devant une liste de musique : la flèche doublait donc ce geste dans une colonne à elle. Elle coûtait une trentaine de pixels, sa largeur et son espace de colonne, sur les trois cents que la rangée accorde au titre — un dixième du nom lisible échangé contre un raccourci vers ce que le nom faisait déjà. La grille de la rangée n'a plus qu'une colonne. Elle était déclarée trois fois, dont une à cinq colonnes : seule la dernière déclaration s'appliquait, les deux autres décrivaient une table qui avait eu des colonnes BPM et Actions. Le BPM n'y est plus une colonne depuis longtemps, il se lit sur la ligne du titre.

La progression de l'indicateur compact est de nouveau interactive depuis le jalon 0.0.9. Un clic ou un glissement transmet une position en millisecondes au moteur natif, qui la borne à la durée et conserve l'état de lecture précédent. Le contrôle est désactivé pendant la lecture de la timeline afin de ne pas rouvrir un second périphérique audio concurrent.

### 7. Transport et moteur audio

Le moteur audio est l'autorité temporelle pendant la lecture. L'horloge de l'interface ne doit jamais servir à synchroniser les pistes.

Pour chaque portion audio traitée, le moteur doit :

1. déterminer la position exacte du transport;
2. obtenir le BPM cible dans la courbe globale;
3. déterminer quels clips sont actifs;
4. lire leurs données sources;
5. appliquer le time-stretch requis sans changer leur tonalité;
6. aligner leurs beats sur la grille du projet;
7. mixer les trois pistes en float32;
8. appliquer le traitement du bus master;
9. envoyer le résultat vers la sortie stéréo.

Play, Pause et le repositionnement de la tête de lecture doivent tous reprendre à une position déterministe et alignée à l'échantillon près. La fluidité visuelle de la tête de lecture est secondaire à la stabilité de l'audio.

Dans le jalon 0.0.14, `TempoMap` est l'autorité commune. Elle a d'abord intégré une rampe **continue** : le BPM variant linéairement dans l'espace musical, le temps exact d'un beat venait d'une intégrale logarithmique et son inverse d'une exponentielle. Ces deux formes closes ont disparu avec la quantification par temps — un temps durant exactement `60 / bpm`, la somme s'accumule une fois pour toutes dans une table et se relit par dichotomie. Voir « Le tempo change sur les temps ». La source Rodio demande toujours les échantillons en ordre; chaque clip actif met en cache les débuts sources de deux grains, effectue l'interpolation PCM et leur fondu croisé, puis les trois pistes sont additionnées en `f32`. La protection de niveau et la sortie restent elles aussi en float32. Aucun buffer du mix complet, resampling varispeed ou changement de hauteur n'est produit.

### 8. Effets et routage

Le chemin de signal est aujourd’hui le suivant : source du clip, time-stretch, égaliseur du clip, filtre de la voie, volume, panoramique, bitcrush, Duck ciblé, puis sommation. Le master applique le compresseur et la teinte de console, reçoit les retours d’effets, puis applique le limiteur et la borne d’écoute avant la mesure des niveaux L/R.

Cette section décrivait autrefois cette chaîne comme un projet. Elle est implémentée : le détail de chaque module et le raisonnement derrière son caractère se trouvent dans « Effets internes modulaires », plus haut dans ce document. Le sidechain n'a pas d'interrupteur global — un clip porte la clé ou ne la porte pas —, et son détecteur écoute le clip-clé réel plutôt qu'une copie interne.

Ce qui reste effectivement à faire : un graphe de routage général, dans lequel une voie pourrait alimenter le détecteur d'un module sans changer sa destination audible. Un tel graphe devra interdire les boucles de rétroaction dès sa première version. La compensation automatique de latence et l'automation des paramètres d'effet ne seront ajoutées que lorsqu'un effet les rendra nécessaires; aucun module actuel n'introduit de latence à compenser.

### 9. Persistance et cache

Deux catégories de données doivent rester séparées :

- le projet, qui contient les choix créatifs de l'utilisateur;
- le cache d'analyse, qui contient des résultats reproductibles associés aux fichiers audio.

La suppression d'un cache ne doit pas détruire un projet. Le logiciel doit pouvoir reconstruire les formes d'onde et les analyses manquantes.

L'unique projet courant reste enregistré dans `library.sqlite3` : c'est l'état qu'on retrouve au lancement, sans rien demander. Le format exportable existe depuis `Save` / `Load` — un fichier `.mixcanvas` décrit plus haut — mais il ne remplace pas ce stockage, il le sérialise. Plusieurs projets ouverts en même temps restent hors portée.

## Flux principal

1. L'utilisateur ajoute un dossier ou des fichiers à la bibliothèque.
2. L'analyse produit le BPM, la beatgrid, le premier temps et la forme d'onde.
3. L'utilisateur peut écouter le fichier avec Preview et corriger l'analyse.
4. Il glisse le fichier sur l'une des trois pistes.
5. Le clip s'aligne sur la grille musicale globale.
6. La courbe de tempo indique le BPM cible à chaque position.
7. Le moteur adapte continuellement chaque clip actif à ce BPM sans changer sa tonalité.
8. Le mix float32 est envoyé vers le bus master puis vers la sortie stéréo.

## Critères techniques de réussite de la version 0.1

- Deux morceaux correctement analysés restent alignés pendant une rampe de tempo.
- La tonalité perçue ne change pas lorsque le tempo varie.
- Le déplacement d'un clip conserve son alignement musical.
- Play/Pause et le repositionnement ne produisent pas de dérive entre les pistes.
- Une analyse incorrecte peut être corrigée sans modifier le fichier source.
- Les travaux d'analyse n'interrompent pas la lecture.
- Le mixage interne reste en float32 jusqu'au traitement de sortie.
- Un projet sauvegardé se rouvre avec les mêmes clips, marqueurs et alignements.

## Hors portée de la version 0.1

- vidéo;
- détection et harmonisation de tonalité;
- hébergement de plugins audio externes;
- graphe de routage général et compensation automatique de latence;
- support complet des morceaux à tempo source variable;
- intégrations avec des bibliothèques DJ externes;
- courbes de tempo libres;
- ouverture simultanée de plusieurs projets;
- fonctions de performance DJ en direct.

## Non-objectifs du produit

- héberger des plugins VST3, Audio Unit ou tout autre plugin tiers;
- fournir une API binaire permettant de charger des effets externes;
- devenir une station audio généraliste ou un environnement de développement de plugins.

## Décisions encore ouvertes

- moteur de time-stretch définitif après l'évaluation musicale de l'algorithme maison 0.0.6;
- format du fichier de projet;
- limites définitives de time-stretch avant d'afficher un avertissement;
- présence ou non d'un export audio dans la version 0.1.
- emplacement des chaînes d'effets dans l'interface et ordre de traitement modifiable ou fixe;
- procédure de distribution des binaires, du code source correspondant et des avis de licences tierces;

## Les effets joués — livrés dans la 1.5.0

Quatre effets qu'on **tient** pendant que le mix tourne, et dont le geste
s'écrit sur la timeline. Ils partagent tout sauf leur routage.

### Ce qui est commun

Un effet est un **paramètre**, pas un jeu de fonctions. `PlayedEffect` est une
énumération sérialisée telle quelle vers l'interface, et une seule écriture de
passe, un seul effacement, une seule conversion des nœuds en images servent les
quatre. Quatre commandes Tauri au total, là où un chemin par effet en aurait
demandé seize. Le nom de chaque effet est un contrat entre les deux langages, et
il est testé : une divergence n'apparaîtrait ni à la compilation ni à l'œil, la
commande échouerait à l'exécution et l'effet serait muet.

Chaque effet a **sa table** — `timeline_reverb_nodes`, `timeline_flanger_nodes`,
`timeline_bitcrush_nodes`, `timeline_delay_nodes` — plutôt qu'une table commune
à colonne discriminante. Des tables jumelles se relisent; un discriminant oblige
à vérifier partout qu'on a filtré sur le bon effet.

Une passe s'écrit en **quatre nœuds** : zéro, un, un, zéro. Les rampes tombent à
l'intérieur — un huitième de temps à la montée, trois quarts à la descente — et
se partagent la place au prorata sur une passe trop courte. Ce sont les mêmes
valeurs que celles que le moteur applique au geste vivant : les faire diverger
donnerait une passe enregistrée qui ne ressemble pas à ce qu'on a joué.

Le geste vivant et la passe enregistrée se combinent **par le maximum**, jamais
par une somme : rejouer par-dessus doit s'entendre comme le même effet, pas
comme le double.

### Ce qui les sépare : le routage

Trois sont des **départs**. L’envoi est pris après le filtre, le volume,
le panoramique, le bitcrush et le Duck de la piste. Le retour se somme au
master après le compresseur, avant le VU et le limiteur. Les queues
échappent ainsi au pompage du sidechain, et le limiteur les voit.

Le bitcrush est un **insert**. Sommé au sec, on entendrait le son propre avec du
grain par-dessus, alors que ce qu'on lui demande est de *remplacer* le son
propre. Il agit donc sur la contribution de la piste, en fondu, et **avant** les
trois départs : on entend la pièce et l'écho du son broyé, l'ordre d'une chaîne
réelle.

### L'état des effets n'appartient pas au plan

Les queues vivent sur le moteur, dans un `EffectTails` partagé, et non dans la
source. Une source ne dure que jusqu'à la prochaine édition : écrire une passe
reconstruit le plan, et une pièce reconstruite est une pièce vide. La queue
mourait donc à l'instant précis où l'on relâchait le bouton — celui où elle
devait commencer.

Le verrou est pris une fois par image stéréo pendant le mixage.
La source vide les retours dans `try_seek` uniquement si le moteur a
signalé un saut volontaire (`jump_requested`). Une édition en lecture
conserve les queues ; après édition en pause, `reset_changed` ne vide
que les familles concernées.

Les budgets de queue sont exprimés **en secondes** et convertis pour la
fréquence de sortie réelle. Écrits en images à 48 kHz, ils étaient coupés de
moitié sur une interface à 96 kHz.

### Ce que la timeline en montre

Une région par passe, teintée de la couleur de son effet, avec un dégradé dont
les arrêts reprennent **les nœuds eux-mêmes**. Un dégradé à pourcentages fixes
montrait autre chose que ce qui jouait, et l'écart changeait de sens selon la
longueur de la passe.

Là où plusieurs effets se recouvrent, des hachures diagonales alternent leurs
couleurs : deux teintes translucides superposées donnent une troisième couleur
qui ne dit ni l'une ni l'autre.

La teinte est un **fond, pas un contrôle** : elle n'intercepte pas le pointeur.
Tant qu'elle le faisait, elle volait le clic gauche destiné à la piste, et la
tête de lecture cessait de suivre. Le clic droit passe par la voie, qui sait
déjà convertir une abscisse en beat.

Comme toutes les autres couches, les régions sont **fenêtrées** : seules celles
qui touchent la vue entrent dans le document.

### La baie, et le panneau qu'elle remplace

Les pastilles ont d'abord vécu dans un panneau flottant, posé sur la colonne de
la bibliothèque, qu'une touche `MIX FX` ouvrait et refermait. Elles sont
maintenant **dans la console**, à côté du transport.

Ce qui a rendu la place : la barre du haut portait 201 px morts entre le
VU-mètre et `BOUNCE MIX`, et les deux touches `MIX FX` et `AUTO` en occupaient
138 de plus. Les 339 px qui en résultent tiennent la grille entière — trois
voies de cinq pastilles. `AUTO` n'a pas disparu pour autant : l'autoplay est
une règle sur ce que fait un clic dans la timeline, donc il est descendu sur le
transport, en une bande de 15 px au bas de `PLAY`.

Cette coque est un `div` et non un `button`. Un bouton dans un bouton n'est pas
du HTML valide, mais la vraie raison est ailleurs : `PLAY` se refuse pendant la
lecture, et un élément portant `disabled` cesse de recevoir les évènements du
pointeur. La bande aurait été morte au moment précis où elle sert. Le refus
passe donc par `aria-disabled` et par la poignée — la même correction que celle
déjà faite sur les pastilles, pour la même raison.

Ce qu'on y perd est la taille : 57 × 22 px au lieu de 52 carrés. La hauteur de
la barre est le facteur qui limite, et elle ne bouge pas — l'agrandir prendrait
à la timeline, qui est précisément ce qu'on regarde en jouant.

Ce qu'on y gagne dépasse la place. Un panneau qu'il faut ouvrir est un panneau
qu'on oublie de fermer, et celui-ci masquait la colonne qu'il recouvrait. Il
emporte aussi ses propres commandes : `REW` et `FFWD` n'existaient que parce
que sortir du panneau pour rejouer une passe cassait le fil. Les pastilles
étant désormais à côté du transport, le problème qu'elles réglaient a disparu,
et le défilement rapide a été retiré jusque dans le moteur.

**Aucun raccourci clavier.** Il y en a eu quinze, qui empiétaient sur ceux de
la timeline et ont coûté trois correctifs successifs avant d'être retirés
entièrement. Le compromis assumé : à la souris, on ne tient qu'un bouton à la
fois.

### Ce que la barre du haut a appris

Ses quatre ensembles mesuraient 64, 77, 64 et 82 px. L'alignement vertical a
changé deux fois — calé en haut, puis centré — sans qu'aucun des deux ne
puisse marcher : avec dix-huit pixels d'écart, calés en haut les plus courts
creusent un trou en dessous, et centrés chacun flotte à sa propre hauteur.

Ce n'était pas une règle d'alignement à trouver, mais des hauteurs à
rapprocher. Les touches passent de 54 à 68 px, ce qui porte les plaques à 78 —
la hauteur de la **colonne** du VU-mètre, résumé compris, et non celle du seul
bloc de diodes qu'elles suivaient. Les quatre blocs font 78, 77, 82 et 82, et
leurs hauts tiennent dans deux pixels et demi.

## Le bounce : deux limiteurs, et pourquoi ils ne se croisent pas

Le programme en porte deux, et ils ne font pas le même métier.

Celui du moteur est un **garde-fou**. Deux millisecondes d'attaque, puis
`clamp(±0.98)` : il protège l'écoute d'un dépassement, et il écrête ce qu'il
n'a pas eu le temps de rattraper. C'est acceptable pour surveiller, pas pour
livrer.

Celui du bounce est un **outil**, dans `audio/mastering.rs`. Il voit venir trois
millisecondes, si bien que le gain est **déjà** descendu quand la crête se
présente : le dépassement devient impossible plutôt qu'improbable. Un limiteur
temps réel ne peut pas s'offrir ce retard; un rendu hors ligne ne paie rien
pour lui.

### Ce que l'anticipation demande

Le gain à appliquer est celui que réclame la crête la plus forte **à venir**
dans la fenêtre. Le relire à chaque échantillon coûterait une centaine de
comparaisons par image, soit dix milliards d'opérations sur un mix de quarante
minutes. Une file monotone donne le minimum glissant en temps constant : chaque
candidat y entre et en sort une fois.

Sa fenêtre vaut `L + 1` images et non `L`, et cette unité compte. L'image qui
sort à l'instant `n` est entrée en `n − L`; une fenêtre de `L` couvrirait tout
ce qui la suit **sauf elle-même**, et une crête isolée suivie de silence
échappait ainsi à sa propre exigence. Le test l'a prise à deux millièmes de
décibel au-dessus du plafond.

### Le seuil remonte le niveau

Descendre le seuil de 3,7 dB sous un plafond de 0,1 revient à demander 3,6 dB
de gain, et c'est voulu : c'est le comportement des limiteurs de mastering. Un
seuil qui se contenterait de déclencher la limitation donnerait un bouton dont
on ne s'expliquerait pas qu'il ne change rien. La boîte affiche le gain calculé,
parce que deux nombres négatifs ne le disent pas.

### Les deux ne coexistent pas dans un rendu

Armer l'outil recopie le plan **sans** le garde-fou. Ce n'est pas un caprice :
0,98 vaut −0,18 dBFS, donc en dessous d'un plafond de mastering ordinaire. Le
garde-fou serait le limiteur effectif, et son écrêtage trancherait les
transitoires avant que l'autre ne les voie. Il continue de protéger l'écoute,
qui est son métier.

## Le MP3, et la marge qu'il réclame

LAME 3.100 est compilé dans l'exécutable. Le mix y entre en **flottant**, par
`lame_encode_buffer_ieee_float`, qui prend l'échelle −1 à +1 — celle du moteur.
Il n'est donc jamais quantifié en seize bits avant d'être encodé : la façon
habituelle de fabriquer un MP3, à partir d'un WAV déjà arrondi, ferait deux
conversions et donnerait au codeur un bruit de dither à conserver.

`Quality::Best` et 320 kbit/s constants, en stéréo simple plutôt qu'en stéréo
joint : à ce débit rien ne force les deux canaux à mutualiser, et les passes
d'effets travaillent l'image stéréo.

Choisir le MP3 descend le plafond à −1 dB. Mesuré sur un mix de soixante-trois
minutes : le WAV s'arrête net à −0,0997 dB, le MP3 décodé monte jusqu'à
**+0,385**. Un codec avec perte ne reconstruit pas les crêtes à l'identique, et
un lecteur qui écrête à zéro tranche ces dépassements. Ce n'est pas un réglage
de plus dans la fenêtre — le champ du plafond existe déjà et prend la valeur
que le format réclame.

Le même mix mesuré dans les deux formats donne, par bande : **+0,0001 dB** en
pleine bande, **+0,0012** sous 200 Hz, **+0,025** au-dessus de 8 kHz. Le codec
ne mange rien d'audible; ce qu'il change, ce sont les crêtes.

## Tourner la grille d'un temps

L'analyse pose parfois le premier temps sur le deux ou le trois de la mesure :
la grille est juste, elle est seulement tournée. `shift_downbeat` déplace le
premier temps d'un nombre entier de temps sans toucher au tempo, et passe par
`update_beatgrid_correction` plutôt que d'écrire lui-même — c'est là que vivent
la validation, la borne de fin, et la règle qui **efface** la correction quand
elle retombe sur l'analyse. Un `+1` suivi d'un `−1` ne laisse donc pas le
morceau marqué comme corrigé.

Un temps en arrière depuis le tout début tomberait avant zéro. Il repart alors
une mesure plus loin : mêmes temps forts, place valide.

## L'historique ne garde pas les waveforms

Un instantané porte ses clips, et un clip porte les crêtes dessinées de tout
son audio. Sur cinquante niveaux d'annulation, la même image décodée était
recopiée cinquante fois — mesuré sur une session de vingt clips, quinze
mébioctets par niveau et sept cents mébioctets au total, de loin le plus gros
poste du programme.

`UndoRedoHistory` prend un crochet appliqué au **seul** endroit où un état entre
dans une pile, et les trois entrées y passent : `push`, la bascule de `undo`
vers redo, et celle de `redo` vers undo. Les alléger aux trois appels de
l'application aurait été le motif qui dérive.

Toute l'économie repose sur un fait vérifié par un test : `restore_snapshot` ne
lit jamais `clip.waveform`, et l'instantané qu'il **renvoie** est relu de la
base. L'interface se redessine sur cette réponse, pas sur ce qu'on a envoyé.
