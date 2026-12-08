//! Names for the numbers a loot profile stores: item value keys, object
//! classes, skills, and the values some keys hold (materials, wield skills,
//! weapon masteries, armor sets). A profile only ever holds the numbers;
//! these are for the eye, and a number without a name is shown as itself.
//!
//! The names and lists come first from VTClassic's own editor (its
//! `IntValueKey`, `DoubleValueKey`, `StringValueKey`, `VTCSkillID` and
//! `GameInfo`), which is what a VTank player knows them by; every other key
//! follows under the name the ACE and Decal tables give it, so a profile
//! naming one still shows a name.

use std::sync::OnceLock;

/// A named number, for pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The number the file stores.
    pub id: i64,
    /// What it is called.
    pub name: String,
    /// In VTClassic's own list: offered first, ahead of the rest.
    pub common: bool,
}

/// The kind of value a key reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// An int ("long") value key.
    Int,
    /// A double value key.
    Double,
    /// A string value key.
    Text,
}

// VTClassic's lists.
const VTC_INT_KEYS: &str = "Species=2 Burden=5 EquippedSlots=10 RareId=17 Value=19 TotalValue=20 SkillCreditsAvail=24 CreatureLevel=25 RestrictedToToD=26 ArmorLevel=28 Rank=30 Bonded=33 NumberFollowers=35 Unenchantable=36 LockpickDifficulty=38 Deaths=43 WandElemDmgType=45 MinLevelRestrict=86 MaxLevelRestrict=87 LockpickSkillBonus=88 AffectsVitalId=89 AffectsVitalAmt=90 UsesTotal=91 UsesRemaining=92 DateOfBirth=98 Workmanship=105 Spellcraft=106 CurrentMana=107 MaximumMana=108 LoreRequirement=109 RankRequirement=110 PortalRestrictions=111 Gender=113 Attuned=114 SkillLevelReq=115 ManaCost=117 Age=125 XPForVPReduction=129 Material=131 WieldReqType=158 WieldReqAttribute=159 WieldReqValue=160 SlayerSpecies=166 CooldownSeconds=167 NumberItemsSalvagedFrom=170 NumberTimesTinkered=171 DescriptionFormat=172 PagesUsed=174 PagesTotal=175 ActivationReqSkillId=176 GemSettingQty=177 GemSettingType=178 Imbued=179 Heritage=188 FishingSkill=192 KeysHeld=193 ElementalDmgBonus=204 ArmorSetID=265 ItemMaxLevel=319 CloakChanceType=352 WeaponMasteryCategory=353 SummoningGemBuffedSkillReq=367 SummoningGemLevelReq=369 DamRating=370 DamResistRating=371 CritRating=372 CritResistRating=373 CritDamRating=374 CritDamResistRating=375 HealBoostRating=376 VitalityRating=379 Type=218103808 Icon=218103809 Container=218103810 Landblock=218103811 ItemSlots=218103812 PackSlots=218103813 StackCount=218103814 StackMax=218103815 AssociatedSpell=218103816 Slot=218103817 Wielder=218103818 WieldingSlot=218103819 Monarch=218103820 Coverage=218103821 EquipableSlots=218103822 EquipType=218103823 IconOutline=218103824 MissileType=218103825 UsageMask=218103826 HouseOwner=218103827 HookMask=218103828 HookType=218103829 Model=218103830 Flags=218103831 CreateFlags1=218103832 CreateFlags2=218103833 Category=218103834 Behavior=218103835 MagicDef=218103836 SpecialProps=218103837 SpellCount=218103838 WeapSpeed=218103839 EquipSkill=218103840 DamageType=218103841 MaxDamage=218103842 Unknown10=218103843 Unknown100000=218103844 Unknown800000=218103845 Unknown8000000=218103846 PhysicsDataFlags=218103847 ActiveSpellCount=218103848 IconOverlay=218103849 IconUnderlay=218103850";

const VTC_DOUBLE_KEYS: &str = "ManaRateOfChange=5 MeleeDefenseBonus=29 ManaTransferEfficiency=87 HealingKitRestoreBonus=100 ManaStoneChanceDestruct=137 ManaCBonus=144 MissileDBonus=149 MagicDBonus=150 ElementalDamageVersusMonsters=152 SlashProt=167772160 PierceProt=167772161 BludgeonProt=167772162 AcidProt=167772163 LightningProt=167772164 FireProt=167772165 ColdProt=167772166 Heading=167772167 ApproachDistance=167772168 SalvageWorkmanship=167772169 Scale=167772170 Variance=167772171 AttackBonus=167772172 Range=167772173 DamageBonus=167772174";

const VTC_STRING_KEYS: &str = "Name=1 Title=5 Inscription=7 InscribedBy=8 FellowshipName=10 UsageInstructions=14 SimpleDescription=15 FullDescription=16 MonarchName=21 OnlyActivatedBy=25 Patron=35 PortalDestination=38 LastTinkeredBy=39 ImbuedBy=40 DateBorn=43 SecondaryName=184549376";

const VTC_SKILLS: &str = "Axe=1 Bow=2 Crossbow=3 Dagger=4 Mace=5 MeleeDefense=6 MissileDefense=7 Spear=9 Staff=10 Sword=11 ThrownWeapons=12 Unarmed=13 ArcaneLore=14 MagicDefense=15 ManaConversion=16 ItemTinkering=18 AssessPerson=19 Deception=20 Healing=21 Jump=22 Lockpick=23 Run=24 AssessCreature=27 WeaponTinkering=28 ArmorTinkering=29 MagicItemTinkering=30 CreatureEnchantment=31 ItemEnchantment=32 LifeMagic=33 WarMagic=34 Leadership=35 Loyalty=36 Fletching=37 Alchemy=38 Cooking=39 Salvaging=40 TwoHandedCombat=41 Gearcraft=42 Void=43 HeavyWeapons=44 LightWeapons=45 FinesseWeapons=46 MissileWeapons=47 Shield=48 DualWield=49 Recklessness=50 SneakAttack=51 DirtyFighting=52 Summoning=54";

// Every other key, as ACE (below 218103808) and Decal name them.
const OTHER_INT_KEYS: &str = "ItemType=1 CreatureType=2 PaletteTemplate=3 ClothingPriority=4 Burden=5 ItemsCapacity=6 ContainersCapacity=7 Mass=8 ValidLocations=9 CurrentWieldedLocation=10 MaxStackSize=11 StackSize=12 StackUnitEncumbrance=13 StackUnitMass=14 StackUnitValue=15 ItemUseable=16 RareId=17 UiEffects=18 Value=19 CoinValue=20 TotalExperience=21 AvailableCharacter=22 TotalSkillCredits=23 AvailableSkillCredits=24 Level=25 AccountRequirements=26 ArmorType=27 ArmorLevel=28 AllegianceCpPool=29 AllegianceRank=30 ChannelsAllowed=31 ChannelsActive=32 Bonded=33 MonarchsRank=34 AllegianceFollowers=35 ResistMagic=36 ResistItemAppraisal=37 ResistLockpick=38 DeprecatedResistRepair=39 CombatMode=40 CurrentAttackHeight=41 CombatCollisions=42 NumDeaths=43 Damage=44 DamageType=45 DefaultCombatStyle=46 AttackType=47 WeaponSkill=48 WeaponTime=49 AmmoType=50 CombatUse=51 ParentLocation=52 PlacementPosition=53 WeaponEncumbrance=54 WeaponMass=55 ShieldValue=56 ShieldEncumbrance=57 MissileInventoryLocation=58 FullDamageType=59 WeaponRange=60 AttackersSkill=61 DefendersSkill=62 AttackersSkillValue=63 AttackersClass=64 Placement=65 CheckpointStatus=66 Tolerance=67 TargetingTactic=68 CombatTactic=69 HomesickTargetingTactic=70 NumFollowFailures=71 FriendType=72 FoeType=73 MerchandiseItemTypes=74 MerchandiseMinValue=75 MerchandiseMaxValue=76 NumItemsSold=77 NumItemsBought=78 MoneyIncome=79 MoneyOutflow=80 MaxGeneratedObjects=81 InitGeneratedObjects=82 ActivationResponse=83 OriginalValue=84 NumMoveFailures=85 MinLevel=86 MaxLevel=87 LockpickMod=88 BoosterEnum=89 BoostValue=90 MaxStructure=91 Structure=92 PhysicsState=93 TargetType=94 RadarBlipColor=95 EncumbranceCapacity=96 LoginTimestamp=97 CreationTimestamp=98 PkLevelModifier=99 GeneratorType=100 AiAllowedCombatStyle=101 LogoffTimestamp=102 GeneratorDestructionType=103 ActivationCreateClass=104 Workmanship=105 Spellcraft=106 CurrentMana=107 MaxMana=108 LoreRequirement=109 RankRequirement=110 PortalBitmask=111 AdvocateLevel=112 Gender=113 Attuned=114 SkillLevelRequirement=115 GateLogic=116 ManaCost=117 Logoff=118 Active=119 AttackHeight=120 NumAttackFailures=121 AiCpThreshold=122 AiAdvancementStrategy=123 Version=124 Age=125 VendorHappyMean=126 VendorHappyVariance=127 CloakStatus=128 VitaeCpPool=129 NumServicesSold=130 MaterialType=131 NumAllegianceBreaks=132 ShowableOnRadar=133 PlayerKillerStatus=134 VendorHappyMaxItems=135 ScorePageNum=136 ScoreConfigNum=137 ScoreNumScores=138 DeathLevel=139 AiOptions=140 OpenToEveryone=141 GeneratorTimeType=142 GeneratorStartTime=143 GeneratorEndTime=144 GeneratorEndDestructionType=145 XpOverride=146 NumCrashAndTurns=147 ComponentWarningThreshold=148 HouseStatus=149 HookPlacement=150 HookType=151 HookItemType=152 AiPpThreshold=153 GeneratorVersion=154 HouseType=155 PickupEmoteOffset=156 WeenieIteration=157 WieldRequirements=158 WieldSkillType=159 WieldDifficulty=160 HouseMaxHooksUsable=161 HouseCurrentHooksUsable=162 AllegianceMinLevel=163 AllegianceMaxLevel=164 HouseRelinkHookCount=165 SlayerCreatureType=166 ConfirmationInProgress=167 ConfirmationTypeInProgress=168 TsysMutationData=169 NumItemsInMaterial=170 NumTimesTinkered=171 AppraisalLongDescDecoration=172 AppraisalLockpickSuccessPercent=173 AppraisalPages=174 AppraisalMaxPages=175 AppraisalItemSkill=176 GemCount=177 GemType=178 ImbuedEffect=179 AttackersRawSkillValue=180 ChessRank=181 ChessTotalGames=182 ChessGamesWon=183 ChessGamesLost=184 TypeOfAlteration=185 SkillToBeAltered=186 SkillAlterationCount=187 HeritageGroup=188 TransferFromAttribute=189 TransferToAttribute=190 AttributeTransferCount=191 FakeFishingSkill=192 NumKeys=193 DeathTimestamp=194 PkTimestamp=195 VictimTimestamp=196 HookGroup=197 AllegianceSwearTimestamp=198 HousePurchaseTimestamp=199 RedirectableEquippedArmorCount=200 MeleeDefenseImbuedEffectTypeCache=201 MissileDefenseImbuedEffectTypeCache=202 MagicDefenseImbuedEffectTypeCache=203 ElementalDamageBonus=204 ImbueAttempts=205 ImbueSuccesses=206 CreatureKills=207 PlayerKillsPk=208 PlayerKillsPkl=209 RaresTierOne=210 RaresTierTwo=211 RaresTierThree=212 RaresTierFour=213 RaresTierFive=214 AugmentationStat=215 AugmentationFamilyStat=216 AugmentationInnateFamily=217 ItemAttributeLimit=257 ItemAttributeLevelLimit=258 ItemAttribute2ndLimit=259 ItemAttribute2ndLevelLimit=260 CharacterTitleId=261 NumCharacterTitles=262 ResistanceModifierType=263 FreeTinkersBitfield=264 EquipmentSetId=265 PetClass=266 Lifespan=267 RemainingLifespan=268 UseCreateQuantity=269 WieldRequirements2=270 WieldSkillType2=271 WieldDifficulty2=272 WieldRequirements3=273 WieldSkillType3=274 WieldDifficulty3=275 WieldRequirements4=276 WieldSkillType4=277 WieldDifficulty4=278 Unique=279 SharedCooldown=280 Faction1Bits=281 Faction2Bits=282 Faction3Bits=283 Hatred1Bits=284 Hatred2Bits=285 Hatred3Bits=286 SocietyRankCelhan=287 SocietyRankEldweb=288 SocietyRankRadblo=289 HearLocalSignals=290 HearLocalSignalsRadius=291 Cleaving=292 ImbuedEffect2=303 ImbuedEffect3=304 ImbuedEffect4=305 ImbuedEffect5=306 DamageRating=307 DamageResistRating=308 ImbueStackingBits=311 HealOverTime=312 CritRating=313 CritDamageRating=314 CritResistRating=315 CritDamageResistRating=316 HealingResistRating=317 DamageOverTime=318 ItemMaxLevel=319 ItemXpStyle=320 EquipmentSetExtra=321 AetheriaBitfield=322 HealingBoostRating=323 HeritageSpecificArmor=324 AlternateRacialSkills=325 WeaknessRating=329 NetherOverTime=330 NetherResistRating=331 LuminanceAward=332 RestrictInteraction=346 UseCreatesContractId=349 DotResistRating=350 LifeResistRating=351 CloakWeaveProc=352 WeaponType=353 MeleeMastery=354 RangedMastery=355 SneakAttackRating=356 RecklessnessRating=357 DeceptionRating=358 CombatPetRange=359 WeaponAuraDamage=360 WeaponAuraSpeed=361 SummoningMastery=362 HeartbeatLifespan=363 UseLevelRequirement=364 UseRequiresSkill=366 UseRequiresSkillLevel=367 UseRequiresSkillSpec=368 UseRequiresLevel=369 GearDamage=370 GearDamageResist=371 GearCrit=372 GearCritResist=373 GearCritDamage=374 GearCritDamageResist=375 GearHealingBoost=376 GearNetherResist=377 GearLifeResist=378 GearMaxHealth=379 PKDamageRating=381 PKDamageResistRating=382 GearPKDamageRating=383 GearPKDamageResistRating=384 Overpower=386 OverpowerResist=387 GearOverpower=388 GearOverpowerResist=389 Enlightenment=390 \
Type=218103808 Icon=218103809 Container=218103810 Landblock=218103811 ItemSlots=218103812 PackSlots=218103813 StackCount=218103814 StackMax=218103815 AssociatedSpell=218103816 SlotLegacy=218103817 Wielder=218103818 WieldingSlot=218103819 Monarch=218103820 Coverage=218103821 EquipableSlots=218103822 EquipType=218103823 IconOutline=218103824 MissileType=218103825 UsageMask=218103826 HouseOwner=218103827 HookMask=218103828 HookType(Decal)=218103829 Setup=218103830 ObjectDescriptionFlags=218103831 CreateFlags1=218103832 CreateFlags2=218103833 Category=218103834 Behavior=218103835 MagicDef=218103836 SpecialProps=218103837 SpellCount=218103838 WeapSpeed=218103839 EquipSkill=218103840 DamageType(Decal)=218103841 MaxDamage=218103842 Unknown10=218103843 Unknown100000=218103844 Unknown800000=218103845 Unknown8000000=218103846 PhysicsDataFlags=218103847 ActiveSpellCount=218103848 IconOverlay=218103849 IconUnderlay=218103850 EquippedBy=218103851 LastAttacker=218103852 AllegianceObject=218103853 OwnedBy=218103854 Slot=231735296";

const OTHER_DOUBLE_KEYS: &str = "HealthRate=3 StaminaRate=4 ManaRate=5 ArmorModVsSlash=13 ArmorModVsPierce=14 ArmorModVsBludgeon=15 ArmorModVsCold=16 ArmorModVsFire=17 ArmorModVsAcid=18 ArmorModVsElectric=19 CombatSpeed=20 WeaponLength=21 DamageVariance=22 CurrentPowerMod=23 AccuracyMod=24 StrengthMod=25 WeaponDefense=29 BuyPrice=37 SellPrice=38 DefaultScale=39 LockpickMod=40 UseRadius=54 WeaponOffense=62 DamageMod=63 ResistSlash=64 ResistPierce=65 ResistBludgeon=66 ResistFire=67 ResistCold=68 ResistAcid=69 ResistElectric=70 ResistHealthBoost=71 ResistStaminaDrain=72 ResistStaminaBoost=73 ResistManaDrain=74 ResistManaBoost=75 Translucency=76 ItemMinSpellcraftMod=81 ItemMaxSpellcraftMod=82 ItemRankProbability=83 ItemEfficiency=87 HealkitMod=100 BulkMod=110 SizeMod=111 ResistHealthDrain=125 CriticalMultiplier=136 ManaStoneDestroyChance=137 SlayerDamageBonus=138 ManaConversionMod=144 CriticalFrequency=147 WeaponMissileDefense=149 WeaponMagicDefense=150 IgnoreShield=151 ElementalDamageMod=152 IgnoreArmor=155 ProcSpellRate=156 ResistanceModifier=157 AbsorbMagicDamage=159 HealingModifier=164 ArmorModVsNether=165 ResistNether=166 CooldownDuration=167 WeaponAuraOffense=168 WeaponAuraDefense=169 WeaponAuraElemental=170 WeaponAuraManaConv=171 \
SlashProt=167772160 PierceProt=167772161 BludgeonProt=167772162 AcidProt=167772163 LightningProt=167772164 FireProt=167772165 ColdProt=167772166 Heading=167772167 ApproachDistance=167772168 SalvageWorkmanship=167772169 Scale=167772170 Variance=167772171 AttackBonus=167772172 Range=167772173 DamageBonus=167772174";

const OTHER_STRING_KEYS: &str = "Name=1 Title=2 Sex=3 HeritageGroup=4 Template=5 Inscription=7 ScribeName=8 Fellowship=10 MonarchsName=11 LockCode=12 KeyCode=13 Use=14 ShortDesc=15 LongDesc=16 ActivationTalk=17 UseMessage=18 ItemHeritageGroupRestriction=19 PluralName=20 MonarchsTitle=21 ActivationFailure=22 ScribeAccount=23 TownName=24 CraftsmanName=25 Quest=33 PatronsTitle=35 HouseOwnerName=36 QuestRestriction=37 AppraisalPortalDestination=38 TinkerName=39 ImbuerName=40 DisplayName=42 DateOfBirth=43 AllegianceName=47 GearPlatingName=52 SecondaryName=184549376";

const OTHER_SKILLS: &str = "Axe=1 Bow=2 Crossbow=3 Dagger=4 Mace=5 MeleeDefense=6 MissileDefense=7 Sling=8 Spear=9 Staff=10 Sword=11 ThrownWeapon=12 UnarmedCombat=13 ArcaneLore=14 MagicDefense=15 ManaConversion=16 Spellcraft=17 ItemTinkering=18 AssessPerson=19 Deception=20 Healing=21 Jump=22 Lockpick=23 Run=24 Awareness=25 ArmsAndArmorRepair=26 AssessCreature=27 WeaponTinkering=28 ArmorTinkering=29 MagicItemTinkering=30 CreatureEnchantment=31 ItemEnchantment=32 LifeMagic=33 WarMagic=34 Leadership=35 Loyalty=36 Fletching=37 Alchemy=38 Cooking=39 Salvaging=40 TwoHandedCombat=41 Gearcraft=42 VoidMagic=43 HeavyWeapons=44 LightWeapons=45 FinesseWeapons=46 MissileWeapons=47 Shield=48 DualWield=49 Recklessness=50 SneakAttack=51 DirtyFighting=52 Challenge=53 Summoning=54";

const OBJECT_CLASSES: &str = "Unknown=0 MeleeWeapon=1 Armor=2 Clothing=3 Jewelry=4 Monster=5 Food=6 Money=7 Misc=8 MissileWeapon=9 Container=10 Gem=11 SpellComponent=12 Key=13 Portal=14 TradeNote=15 ManaStone=16 Plant=17 BaseCooking=18 BaseAlchemy=19 BaseFletching=20 CraftedCooking=21 CraftedAlchemy=22 CraftedFletching=23 Player=24 Vendor=25 Door=26 Corpse=27 Lifestone=28 HealingKit=29 Lockpick=30 WandStaffOrb=31 Bundle=32 Book=33 Journal=34 Sign=35 Housing=36 Npc=37 Foci=38 Salvage=39 Ust=40 Services=41 Scroll=42";

/// The values `WieldReqAttribute` holds (VTClassic's `GameInfo.getSkillInfo`).
const WIELD_SKILLS: [(&str, i64); 30] = [
    ("Axe (deprecated)", 1),
    ("Bow (deprecated)", 2),
    ("Crossbow (deprecated)", 3),
    ("Dagger (deprecated)", 4),
    ("Mace (deprecated)", 5),
    ("MeleeD", 6),
    ("MissileD", 7),
    ("Spear (deprecated)", 9),
    ("Staff (deprecated)", 10),
    ("Sword (deprecated)", 11),
    ("Thrown Weapons (deprecated)", 12),
    ("Unarmed Combat (deprecated)", 13),
    ("MagicD", 15),
    ("ManaCon", 16),
    ("Creature", 31),
    ("Item", 32),
    ("Life", 33),
    ("War", 34),
    ("Two-Handed Combat", 41),
    ("Void", 43),
    ("Heavy Weapons", 44),
    ("Light Weapons", 45),
    ("Finesse Weapons", 46),
    ("Missile Weapons", 47),
    ("Shield", 48),
    ("Dual Wield", 49),
    ("Recklessness", 50),
    ("Sneak Attack", 51),
    ("Dirty Fighting", 52),
    ("Summoning", 54),
];

/// The values `WeaponMasteryCategory` holds.
const MASTERIES: [(&str, i64); 11] = [
    ("Unarmed Weapon", 1),
    ("Sword", 2),
    ("Axe", 3),
    ("Mace", 4),
    ("Spear", 5),
    ("Dagger", 6),
    ("Staff", 7),
    ("Bow", 8),
    ("Crossbow", 9),
    ("Thrown", 10),
    ("Two Handed Combat", 11),
];

/// The values `ArmorSetID` holds.
const ARMOR_SETS: [(&str, i64); 28] = [
    ("Protective Clothing", 32),
    ("Gladiatorial Clothing", 31),
    ("Dedication", 30),
    ("Lightning Proof", 29),
    ("Cold Proof", 28),
    ("Acid Proof", 27),
    ("Flame Proof", 26),
    ("Interlocking", 25),
    ("Reinforced", 24),
    ("Hardened", 23),
    ("Swift", 22),
    ("Wise", 21),
    ("Dexterous", 20),
    ("Hearty", 19),
    ("Crafter's", 18),
    ("Tinker's", 17),
    ("Defender's", 16),
    ("Archer's", 15),
    ("Adept's", 14),
    ("Soldier's", 13),
    ("Leggings of Perfect Light", 12),
    ("Coat of the Perfect Light", 11),
    ("Arm, Mind, Heart", 10),
    ("Empyrean Rings", 9),
    ("Shou-jen", 8),
    ("Relic Alduressa", 7),
    ("Ancient Relic", 6),
    ("Noble Relic", 5),
];

fn pairs(table: &'static str) -> impl Iterator<Item = (&'static str, i64)> {
    table.split_whitespace().filter_map(|pair| {
        let (name, id) = pair.split_once('=')?;
        Some((name, id.parse().ok()?))
    })
}

/// VTClassic's entries (sorted by name, as its dropdown lists them), then
/// every other number under its other name, made unique where it would
/// repeat one already listed.
fn merged(
    primary: impl Iterator<Item = (&'static str, i64)>,
    others: impl Iterator<Item = (&'static str, i64)>,
) -> Vec<Named> {
    let mut first: Vec<Named> = primary
        .map(|(name, id)| Named {
            id,
            name: name.to_owned(),
            common: true,
        })
        .collect();
    first.sort_by_key(|entry| entry.name.to_ascii_lowercase());
    let mut rest: Vec<Named> = Vec::new();
    for (name, id) in others {
        if first.iter().any(|entry| entry.id == id) {
            continue;
        }
        let name = if first.iter().any(|entry| entry.name == name) {
            format!("{name} ({id})")
        } else {
            name.to_owned()
        };
        rest.push(Named {
            id,
            name,
            common: false,
        });
    }
    rest.sort_by_key(|entry| entry.name.to_ascii_lowercase());
    first.extend(rest);
    first
}

fn listed(entries: &[(&str, i64)]) -> Vec<Named> {
    let mut list: Vec<Named> = entries
        .iter()
        .map(|&(name, id)| Named {
            id,
            name: name.to_owned(),
            common: false,
        })
        .collect();
    list.sort_by_key(|entry| entry.name.to_ascii_lowercase());
    list
}

macro_rules! table {
    ($(#[$doc:meta])* $name:ident => $make:expr) => {
        $(#[$doc])*
        #[must_use]
        pub fn $name() -> &'static [Named] {
            static CELL: OnceLock<Vec<Named>> = OnceLock::new();
            CELL.get_or_init(|| $make)
        }
    };
}

table!(
    /// Int value keys.
    int_keys => merged(pairs(VTC_INT_KEYS), pairs(OTHER_INT_KEYS))
);
table!(
    /// Double value keys.
    double_keys => merged(pairs(VTC_DOUBLE_KEYS), pairs(OTHER_DOUBLE_KEYS))
);
table!(
    /// String value keys.
    string_keys => merged(pairs(VTC_STRING_KEYS), pairs(OTHER_STRING_KEYS))
);
table!(
    /// Object classes.
    object_classes => merged(pairs(OBJECT_CLASSES), std::iter::empty())
);
table!(
    /// Skills.
    skills => merged(pairs(VTC_SKILLS), pairs(OTHER_SKILLS))
);
table!(
    /// What `WieldReqAttribute` holds.
    wield_skills => listed(&WIELD_SKILLS)
);
table!(
    /// What `WeaponMasteryCategory` holds.
    masteries => listed(&MASTERIES)
);
table!(
    /// What `ArmorSetID` holds.
    armor_sets => listed(&ARMOR_SETS)
);
table!(
    /// The materials, by the names item names use.
    materials => {
        let mut entries: Vec<Named> = mosstank_data::material::Material::ALL
            .iter()
            .filter_map(|material| {
                Some(Named {
                    id: i64::from(material.id()),
                    name: material.name()?.to_owned(),
                    common: false,
                })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }
);

/// The entries for a key kind.
#[must_use]
pub fn keys(kind: KeyKind) -> &'static [Named] {
    match kind {
        KeyKind::Int => int_keys(),
        KeyKind::Double => double_keys(),
        KeyKind::Text => string_keys(),
    }
}

/// The name of `id` in `table`.
#[must_use]
pub fn name_in(table: &[Named], id: i64) -> Option<&str> {
    table
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.name.as_str())
}

/// A key's value has names of its own (a material, a skill, a weapon
/// mastery, an armor set): the table to pick it from.
#[must_use]
pub fn value_names(kind: KeyKind, key: i64) -> Option<&'static [Named]> {
    match (kind, key) {
        (KeyKind::Int, 131) => Some(materials()),
        (KeyKind::Int, 159) => Some(wield_skills()),
        (KeyKind::Int, 271 | 274 | 277 | 218103840 | 176) => Some(skills()),
        (KeyKind::Int, 353) => Some(masteries()),
        (KeyKind::Int, 265) => Some(armor_sets()),
        _ => None,
    }
}

/// Whether the client knows a key's value only once the item is appraised
/// (identified): the plugin's own list.
#[must_use]
pub fn needs_id(kind: KeyKind, key: i64) -> bool {
    let Ok(key) = u32::try_from(key) else {
        return true;
    };
    match kind {
        KeyKind::Int => mosstank_loot::requirements::is_identified_int_key(key),
        KeyKind::Double => mosstank_loot::requirements::is_identified_double_key(key),
        KeyKind::Text => mosstank_loot::requirements::is_identified_string_key(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vtclassic_names_come_first_and_every_other_key_follows() {
        assert_eq!(name_in(int_keys(), 28), Some("ArmorLevel"));
        assert_eq!(name_in(int_keys(), 131), Some("Material"));
        assert_eq!(name_in(int_keys(), 370), Some("DamRating"));
        assert_eq!(name_in(int_keys(), 218103842), Some("MaxDamage"));
        assert_eq!(name_in(int_keys(), 307), Some("DamageRating"));
        assert_eq!(name_in(double_keys(), 144), Some("ManaCBonus"));
        assert_eq!(name_in(double_keys(), 22), Some("DamageVariance"));
        assert_eq!(name_in(string_keys(), 184549376), Some("SecondaryName"));
        assert_eq!(name_in(object_classes(), 39), Some("Salvage"));
        assert_eq!(name_in(skills(), 43), Some("Void"));
        assert_eq!(name_in(skills(), 17), Some("Spellcraft"));
        assert_eq!(name_in(materials(), 0x3D), Some("Iron"));
        assert_eq!(name_in(armor_sets(), 10), Some("Arm, Mind, Heart"));
        assert_eq!(name_in(wield_skills(), 44), Some("Heavy Weapons"));
        let common = int_keys().iter().take_while(|entry| entry.common).count();
        assert_eq!(common, pairs(VTC_INT_KEYS).count());
        for table in [int_keys(), double_keys(), string_keys(), skills()] {
            let mut ids: Vec<i64> = table.iter().map(|entry| entry.id).collect();
            let mut names: Vec<&str> = table.iter().map(|entry| entry.name.as_str()).collect();
            ids.sort_unstable();
            names.sort_unstable();
            assert!(
                ids.windows(2).all(|pair| pair[0] != pair[1]),
                "an id is listed twice"
            );
            assert!(
                names.windows(2).all(|pair| pair[0] != pair[1]),
                "a name is listed twice"
            );
        }
    }

    #[test]
    fn keys_the_client_has_without_an_appraisal_need_no_id() {
        assert!(!needs_id(KeyKind::Int, 131));
        assert!(!needs_id(KeyKind::Int, 19));
        assert!(needs_id(KeyKind::Int, 28));
        assert!(!needs_id(KeyKind::Double, 167772169));
        assert!(needs_id(KeyKind::Double, 144));
        assert!(!needs_id(KeyKind::Text, 1));
        assert!(needs_id(KeyKind::Text, 7));
    }
}
