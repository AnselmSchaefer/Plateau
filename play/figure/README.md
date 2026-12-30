# The player's figure

`play/src/figure.glb` is the person the player is seen as (`play/src/figure.rs`): a 17-year-old with
short dark hair, in a white t-shirt, jeans and blue sneakers, 1.72 m to the top of his hair. He was
made in Blender with [MPFB](https://extensions.blender.org/add-ons/mpfb/) (MakeHuman for Blender) from
MakeHuman's CC0 system assets, and rigged with MPFB's game-engine skeleton. The game turns
the chest, neck, upper and lower arms, hands, fingers, thighs, calves, feet and toes from the pose
in `plateau_engine::pose`. The built-in figure samples the ground under each shoe in third person.
The heel follows the foot bone, and the sole flexes around the ball during push-off. The
t-shirt is its own material (`shirt`), dyed the player's colour in a shared world.

## Making him again

1. Blender with MPFB: `blender --online-mode -c extension install mpfb --enable`.
2. MakeHuman's system assets (CC0), unpacked into MPFB's data folder:
   `https://files.makehumancommunity.org/asset_packs/makehuman_system_assets/makehuman_system_assets_cc0.zip`
   into `~/.config/blender/<version>/extensions/.user/blender_org/mpfb/data/`.
3. The t-shirt without MakeHuman's logos printed on it, then the figure:

```bash
MPFB_DATA=~/.config/blender/5.3/extensions/.user/blender_org/mpfb/data
blender -b --python play/figure/clean_shirt.py -- $MPFB_DATA/clothes/male_casualsuit06/male_casualsuit06_diffuse.png /tmp/figure/shirt.png
blender -b --python play/figure/make_figure.py -- /tmp/figure /tmp/figure/shirt.png
python3 play/figure/hem.py /tmp/figure/figure.glb play/src/figure.glb
```

`make_figure.py` also writes `figure.blend`, to change him by hand. What it does, in order: the body
from MakeHuman's sliders (male, 17, slim), skin, eyes, brows, lashes, hair (`short02`, darkened),
clothes (`male_casualsuit06`, the t-shirt split from the jeans) and shoes (`shoes06`); the arms
brought down from MakeHuman's A-pose, the legs straight under the hips and the fingers relaxed, taken
as the rest pose (the game's pose turns the limbs from hanging straight down); plain materials of one
texture each, at most 1024 pixels; scaled to 1.72 m; exported as one `.glb`, its textures inside.

`hem.py` (python3 with numpy, half a minute to three) then gives the t-shirt its shapes for sitting: for each of seven turns of a
thigh and each side a morph target, in which the hem is gathered at the waist in folds and lies off the
jeans. `figure.rs` shows them as the thighs turn (`hem`, `HEMS`). It is run on the figure as
`make_figure.py` leaves it, not on `figure.glb` as it is here.
